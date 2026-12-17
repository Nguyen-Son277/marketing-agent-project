//! Company versioned skill library, package/ZIP importer, and attachment storage service.
//!
//! Mirrors `apps/server/src/services/skill-library.ts` and `skill-import.ts` so `Skills.tsx`
//! can list, create, edit drafts, publish semver snapshots, restore versions, attach reference
//! files, import `.md`/`.zip` bundles, assign skills to agents, and run skill trials.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::io::{Cursor, Read};

use base64::Engine as _;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use ma_core::{now_iso, sha256_hex, slugify, AppError, AppResult};
use ma_db::repos::team::CompanySkillRow;
use ma_db::Repos;
use ma_kb::parse_frontmatter;

const MAX_ATTACHMENT_TOTAL_BYTES: usize = 10 * 1024 * 1024;

/// Attachment file descriptor referenced inside a [`SkillDraft`].
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillFileRef {
    pub path: String,
    pub hash: String,
    pub size: usize,
    pub mime: String,
}

/// Editable draft or published body of a company skill.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillDraft {
    pub title: String,
    pub description: String,
    pub category: String,
    pub body_md: String,
    #[serde(default)]
    pub files: Vec<SkillFileRef>,
}

/// Immutable published version snapshot stored in `skill_versions`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillVersion {
    pub title: String,
    pub description: String,
    pub category: String,
    pub body_md: String,
    #[serde(default)]
    pub files: Vec<SkillFileRef>,
    pub version: String,
    pub author: String,
    pub note: String,
    pub date: String,
}

/// Detailed skill view returned by `GET /api/companies/:cid/skills/:name`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillDetail {
    pub name: String,
    pub title: String,
    pub category: String,
    pub description: String,
    pub builtin: bool,
    pub draft: bool,
    pub revision: i64,
    pub version: Option<String>,
    pub updated: String,
    pub archived: bool,
    pub roles: Vec<String>,
    pub content: SkillDraft,
    pub versions: Vec<SkillVersion>,
    pub original: Option<SkillDraft>,
}

/// Prepared attachment asset ready to insert into `skill_files`.
#[derive(Debug, Clone)]
pub struct PreparedSkillAsset {
    pub file: SkillFileRef,
    pub data_b64: String,
    pub content: String,
    pub mime: String,
}

/// Unpacked skill import bundle produced from `.md` or `.zip` uploads.
#[derive(Debug, Clone)]
pub struct ImportedSkillBundle {
    pub path: String,
    pub name: String,
    pub draft: SkillDraft,
    pub assets: Vec<PreparedSkillAsset>,
}

/// Validates a kebab-case skill code (`[a-z0-9][a-z0-9-]{0,63}`).
pub fn validate_skill_code(code: &str) -> AppResult<()> {
    let re = Regex::new(r"^[a-z0-9][a-z0-9-]{0,63}$").unwrap();
    if !re.is_match(code) {
        return Err(AppError::validation(
            "Skill code must use lowercase ASCII letters, digits, and hyphens (1–64 chars).",
        ));
    }
    Ok(())
}

/// Lists the company skill library together with agent context-budget summaries.
pub fn list_skill_library(repos: &Repos, company_id: &str, manage: bool) -> AppResult<Value> {
    let defs = repos.team.list_agent_defs()?;
    let presets = repos.team.list_presets(company_id)?;
    let preset_by_def: HashMap<String, ma_db::AgentPresetRecord> = presets
        .into_iter()
        .map(|p| (p.agent_def_id.clone(), p))
        .collect();

    let originals: HashMap<String, ma_db::AgentSkillRecord> = repos
        .team
        .list_skills()?
        .into_iter()
        .map(|s| (s.name.clone(), s))
        .collect();
    let company_rows = repos.team.list_company_skills(company_id)?;

    let mut names: BTreeSet<String> = originals.keys().cloned().collect();
    for row in &company_rows {
        if manage || (row.published.is_some() && !row.archived) {
            names.insert(row.name.clone());
        }
    }

    let mut skills = Vec::with_capacity(names.len());
    for name in names {
        if let Ok(detail) = get_skill_detail(repos, company_id, &name, manage) {
            skills.push(json!({
                "name": detail.name,
                "title": detail.title,
                "category": detail.category,
                "description": detail.description,
                "builtin": detail.builtin,
                "draft": detail.draft,
                "revision": detail.revision,
                "version": detail.version,
                "updated": detail.updated,
                "archived": detail.archived,
                "roles": detail.roles,
            }));
        }
    }

    let mut agents = Vec::with_capacity(defs.len());
    for def in defs {
        if let Some(preset) = preset_by_def.get(&def.id) {
            let resolved_model = if preset.enabled {
                repos
                    .team
                    .resolve_agent(company_id, &def.role)
                    .ok()
                    .and_then(|a| a.model)
            } else {
                None
            };
            let budget = match resolved_model.as_ref() {
                Some(m) => preset.context_budget_tokens.min(m.context_window),
                None => preset.context_budget_tokens,
            };
            agents.push(json!({
                "role": def.role,
                "label": preset.display_name.clone().unwrap_or_else(|| def.name.clone()),
                "enabled": preset.enabled,
                "model": resolved_model.map(|m| m.label).unwrap_or_default(),
                "budget": budget,
            }));
        }
    }

    Ok(json!({
        "manage": manage,
        "skills": skills,
        "agents": agents,
    }))
}

/// Loads full detail for a single company or built-in skill.
pub fn get_skill_detail(
    repos: &Repos,
    company_id: &str,
    name: &str,
    manage: bool,
) -> AppResult<SkillDetail> {
    let base = repos.team.find_skill_by_name(name)?;
    let row: Option<CompanySkillRow> = repos
        .team
        .list_company_skills(company_id)?
        .into_iter()
        .find(|r| r.name == name);

    let original = base.as_ref().map(|b| SkillDraft {
        title: b.name.clone(),
        description: b.description.clone(),
        category: b.category.clone(),
        body_md: b.body_md.clone(),
        files: Vec::new(),
    });
    let versions: Vec<SkillVersion> = repos
        .team
        .list_skill_versions(company_id, name)?
        .into_iter()
        .filter_map(|raw| serde_json::from_str::<SkillVersion>(&raw).ok())
        .collect();
    let version = row.as_ref().and_then(|r| r.published.clone());
    let draft_obj: Option<SkillDraft> = if manage {
        row.as_ref()
            .and_then(|r| r.draft.as_deref())
            .and_then(|raw| serde_json::from_str::<SkillDraft>(raw).ok())
    } else {
        None
    };

    let content = draft_obj
        .clone()
        .or_else(|| {
            version.as_deref().and_then(|v| {
                versions
                    .iter()
                    .find(|sv| sv.version == v)
                    .map(|sv| SkillDraft {
                        title: sv.title.clone(),
                        description: sv.description.clone(),
                        category: sv.category.clone(),
                        body_md: sv.body_md.clone(),
                        files: sv.files.clone(),
                    })
            })
        })
        .or_else(|| original.clone())
        .ok_or_else(|| AppError::not_found("Skill not found."))?;

    let archived = row.as_ref().map(|r| r.archived).unwrap_or(false);
    if !manage && archived {
        return Err(AppError::not_found("Skill not found."));
    }

    // Collect assigned agent roles for this skill.
    let defs = repos.team.list_agent_defs()?;
    let presets = repos.team.list_presets(company_id)?;
    let def_by_id: HashMap<String, String> = defs.into_iter().map(|d| (d.id, d.role)).collect();
    let mut roles = Vec::new();
    for p in presets {
        let assigned = repos.team.list_preset_skill_names(&p.id)?;
        if assigned.iter().any(|n| n == name) {
            if let Some(role) = def_by_id.get(&p.agent_def_id) {
                roles.push(role.clone());
            }
        }
    }

    Ok(SkillDetail {
        name: name.to_string(),
        title: content.title.clone(),
        category: content.category.clone(),
        description: content.description.clone(),
        builtin: base.is_some(),
        draft: draft_obj.is_some(),
        revision: row.as_ref().map(|r| r.revision).unwrap_or(0),
        version,
        updated: row.as_ref().map(|r| r.updated.clone()).unwrap_or_default(),
        archived,
        roles,
        content: SkillDraft {
            title: content.title,
            category: content.category,
            description: content.description,
            body_md: content.body_md,
            files: if manage { content.files } else { Vec::new() },
        },
        versions: if manage { versions } else { Vec::new() },
        original: if manage { original } else { None },
    })
}

/// Validates attachment references and saves a skill draft with optimistic revision locking.
pub fn save_skill_draft(
    repos: &Repos,
    company_id: &str,
    name: &str,
    draft: &SkillDraft,
    revision: Option<i64>,
) -> AppResult<SkillDetail> {
    validate_skill_code(name)?;
    let existing_builtin = repos.team.find_skill_by_name(name)?.is_some();
    let existing_row = repos
        .team
        .list_company_skills(company_id)?
        .into_iter()
        .find(|r| r.name == name);

    if revision.is_none() && (existing_builtin || existing_row.is_some()) {
        return Err(AppError::conflict("Skill code already exists."));
    }
    if revision.is_some() {
        let _ = get_skill_detail(repos, company_id, name, true)?;
    }

    let mut seen_paths = HashSet::new();
    let mut total_bytes: usize = 0;
    for f in &draft.files {
        if !seen_paths.insert(f.path.as_str()) {
            return Err(AppError::validation(
                "Duplicate attachment path in skill draft.",
            ));
        }
        let stored = repos
            .team
            .find_skill_file(company_id, &f.hash)?
            .ok_or_else(|| AppError::validation("Referenced skill attachment does not exist."))?;
        total_bytes = total_bytes.saturating_add(f.size);
        let expected_b64_len = f.size.div_ceil(3) * 4;
        if stored.data.len() != expected_b64_len || total_bytes > MAX_ATTACHMENT_TOTAL_BYTES {
            return Err(AppError::validation(
                "Skill attachments exceed 10 MiB or have mismatched size.",
            ));
        }
    }

    let draft_json = serde_json::to_string(draft).map_err(|e| AppError::internal(e.to_string()))?;
    let published = existing_row.as_ref().and_then(|r| r.published.as_deref());
    repos.team.upsert_company_skill(
        company_id,
        name,
        revision.unwrap_or(0),
        Some(&draft_json),
        published,
        false,
    )?;
    get_skill_detail(repos, company_id, name, true)
}

/// Assigns a skill to an exact set of canonical agent roles for `company_id`.
pub fn assign_skill_roles(
    repos: &Repos,
    company_id: &str,
    name: &str,
    target_roles: &[String],
) -> AppResult<()> {
    let defs = repos.team.list_agent_defs()?;
    let presets = repos.team.list_presets(company_id)?;
    let def_by_id: HashMap<String, String> = defs.into_iter().map(|d| (d.id, d.role)).collect();
    let valid_roles: HashSet<&str> = def_by_id.values().map(String::as_str).collect();
    for r in target_roles {
        if !valid_roles.contains(r.as_str()) {
            return Err(AppError::validation(format!("Invalid agent role '{r}'.")));
        }
    }
    let target_set: HashSet<&str> = target_roles.iter().map(String::as_str).collect();
    for p in presets {
        let Some(role) = def_by_id.get(&p.agent_def_id) else {
            continue;
        };
        let mut names = repos.team.list_preset_skill_names(&p.id)?;
        let currently_has = names.iter().any(|n| n == name);
        let should_have = target_set.contains(role.as_str());
        if currently_has == should_have {
            continue;
        }
        if should_have {
            names.push(name.to_string());
        } else {
            names.retain(|n| n != name);
        }
        repos.team.set_preset_skills(&p.id, company_id, &names)?;
    }
    Ok(())
}

/// Publishes the current skill draft into a new semver snapshot (`major.0` or `major.(minor+1)`).
pub fn publish_skill(
    repos: &Repos,
    company_id: &str,
    name: &str,
    revision: i64,
    major: bool,
    note: &str,
    author: &str,
) -> AppResult<SkillDetail> {
    let skill = get_skill_detail(repos, company_id, name, true)?;
    if !skill.draft || skill.content.body_md.trim().is_empty() || skill.archived {
        return Err(AppError::validation(
            "A non-empty active draft is required before publishing.",
        ));
    }
    let (cur_major, cur_minor) = skill
        .versions
        .first()
        .map(|v| {
            let mut parts = v.version.split('.');
            let maj = parts
                .next()
                .and_then(|s| s.parse::<u64>().ok())
                .unwrap_or(0);
            let min = parts
                .next()
                .and_then(|s| s.parse::<u64>().ok())
                .unwrap_or(0);
            (maj, min)
        })
        .unwrap_or((0, 0));
    let next_ver = if cur_major == 0 || major {
        format!("{}.0", cur_major + 1)
    } else {
        format!("{cur_major}.{}", cur_minor + 1)
    };
    let snapshot = SkillVersion {
        title: skill.content.title,
        description: skill.content.description,
        category: skill.content.category,
        body_md: skill.content.body_md,
        files: skill.content.files,
        version: next_ver.clone(),
        author: author.to_string(),
        note: note.to_string(),
        date: now_iso(),
    };
    let snapshot_json =
        serde_json::to_string(&snapshot).map_err(|e| AppError::internal(e.to_string()))?;
    repos
        .team
        .upsert_company_skill(company_id, name, revision, None, Some(&next_ver), false)?;
    repos
        .team
        .insert_skill_version(company_id, name, &next_ver, &snapshot_json)?;
    get_skill_detail(repos, company_id, name, true)
}

/// Prepares a single uploaded skill attachment (validates path, computes SHA-256, extracts text).
pub fn prepare_attachment(raw_path: &str, bytes: &[u8]) -> AppResult<PreparedSkillAsset> {
    let clean_path = sanitize_relative_path(raw_path)?;
    if bytes.is_empty() || bytes.len() > MAX_ATTACHMENT_TOTAL_BYTES {
        return Err(AppError::validation(
            "Attachment size must be between 1 B and 10 MiB.",
        ));
    }
    let hash = sha256_hex(bytes);
    let data_b64 = base64::engine::general_purpose::STANDARD.encode(bytes);
    let mime = guess_mime(&clean_path).to_string();
    let content = ma_kb::extract_uploaded_file(&clean_path, bytes)
        .ok()
        .and_then(|ext| ext.text)
        .unwrap_or_else(|| String::from_utf8_lossy(bytes).to_string());
    Ok(PreparedSkillAsset {
        file: SkillFileRef {
            path: clean_path,
            hash,
            size: bytes.len(),
            mime: mime.clone(),
        },
        data_b64,
        content,
        mime,
    })
}

/// Unpacks an uploaded array of `{ path, data }` (Base64) objects, expanding `.zip` archives.
pub fn unpack_uploaded_files(files_value: &Value) -> AppResult<BTreeMap<String, Vec<u8>>> {
    let items = files_value
        .as_array()
        .ok_or_else(|| AppError::validation("Expected an array of uploaded files."))?;
    let mut out = BTreeMap::new();
    const MAX_SKILL_IMPORT_BYTES: usize = 15 * 1024 * 1024;
    let mut total_bytes = 0usize;

    for item in items {
        let path = item
            .get("path")
            .or_else(|| item.get("name"))
            .and_then(Value::as_str)
            .ok_or_else(|| AppError::validation("Uploaded file entry is missing 'path'."))?;
        let data_b64 = item
            .get("data")
            .and_then(Value::as_str)
            .ok_or_else(|| AppError::validation("Uploaded file entry is missing base64 'data'."))?;
        let raw = base64::engine::general_purpose::STANDARD
            .decode(data_b64.trim())
            .map_err(|_| AppError::validation("Uploaded file contains invalid base64 data."))?;

        if path.to_ascii_lowercase().ends_with(".zip") {
            let cursor = Cursor::new(raw);
            let mut archive = zip::ZipArchive::new(cursor)
                .map_err(|e| AppError::validation(format!("Invalid ZIP archive: {e}")))?;
            for i in 0..archive.len() {
                let entry = archive
                    .by_index(i)
                    .map_err(|e| AppError::validation(format!("ZIP entry error: {e}")))?;
                if entry.is_dir() {
                    continue;
                }
                let entry_name = entry.name().to_string();
                if entry_name.starts_with("__MACOSX/") || entry_name.contains("/._") {
                    continue;
                }
                let mut buf = Vec::new();
                entry
                    .take((MAX_SKILL_IMPORT_BYTES.saturating_sub(total_bytes) + 1) as u64)
                    .read_to_end(&mut buf)
                    .map_err(|e| AppError::validation(format!("Failed reading ZIP entry: {e}")))?;
                total_bytes = total_bytes.saturating_add(buf.len());
                if total_bytes > MAX_SKILL_IMPORT_BYTES {
                    return Err(AppError::validation(
                        "Unpacked archive exceeds 15 MiB limit.",
                    ));
                }
                if let Ok(clean) = sanitize_relative_path(&entry_name) {
                    out.insert(clean, buf);
                }
            }
        } else {
            total_bytes = total_bytes.saturating_add(raw.len());
            if total_bytes > MAX_SKILL_IMPORT_BYTES {
                return Err(AppError::validation("Uploaded files exceed 15 MiB limit."));
            }
            let clean = sanitize_relative_path(path)?;
            out.insert(clean, raw);
        }
    }
    Ok(out)
}

/// Groups unpacked files into importable skill bundles centered around `SKILL.md` (or standalone `.md`).
pub fn import_skill_packages(files_value: &Value) -> AppResult<Vec<ImportedSkillBundle>> {
    let entries = unpack_uploaded_files(files_value)?;
    if entries.is_empty() {
        return Err(AppError::validation("No importable files were found."));
    }

    let mut skill_md_paths: Vec<String> = entries
        .keys()
        .filter(|p| {
            let lower = p.to_ascii_lowercase();
            lower == "skill.md" || lower.ends_with("/skill.md")
        })
        .cloned()
        .collect();

    // Also allow importing standalone markdown files if no SKILL.md is present.
    if skill_md_paths.is_empty() {
        skill_md_paths = entries
            .keys()
            .filter(|p| p.to_ascii_lowercase().ends_with(".md"))
            .cloned()
            .collect();
    }
    if skill_md_paths.is_empty() {
        return Err(AppError::validation(
            "No SKILL.md or markdown skill file found in uploaded package.",
        ));
    }

    let mut bundles = Vec::new();
    for md_path in skill_md_paths {
        let Some(md_bytes) = entries.get(&md_path) else {
            continue;
        };
        let raw_md = String::from_utf8_lossy(md_bytes).to_string();
        let parsed = parse_frontmatter(&raw_md);
        let dir_prefix = md_path
            .rsplit_once('/')
            .map(|(d, _)| format!("{d}/"))
            .unwrap_or_default();
        let fallback_name = md_path
            .rsplit_once('/')
            .map(|(d, _)| d.rsplit('/').next().unwrap_or(d))
            .unwrap_or_else(|| md_path.trim_end_matches(".md"));

        let code_src = parsed
            .title
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(fallback_name);
        let mut code = slugify(code_src);
        if code.is_empty() {
            code = "imported-skill".to_string();
        }
        if code.len() > 64 {
            code.truncate(64);
        }

        let mut assets = Vec::new();
        let mut file_refs = Vec::new();
        if !dir_prefix.is_empty() {
            for (p, bytes) in &entries {
                if p == &md_path || !p.starts_with(&dir_prefix) {
                    continue;
                }
                let rel = p.trim_start_matches(&dir_prefix);
                if let Ok(asset) = prepare_attachment(rel, bytes) {
                    file_refs.push(asset.file.clone());
                    assets.push(asset);
                }
            }
        }

        let title = parsed.title.unwrap_or_else(|| fallback_name.to_string());
        let category = parsed.category.unwrap_or_else(|| "general".to_string());
        let body = parsed.body;
        let description = body
            .lines()
            .map(str::trim)
            .find(|l| !l.is_empty() && !l.starts_with('#'))
            .unwrap_or(&title)
            .chars()
            .take(240)
            .collect();

        bundles.push(ImportedSkillBundle {
            path: md_path,
            name: code,
            draft: SkillDraft {
                title,
                description,
                category,
                body_md: body,
                files: file_refs,
            },
            assets,
        });
    }
    Ok(bundles)
}

fn sanitize_relative_path(raw: &str) -> AppResult<String> {
    let norm = raw.replace('\\', "/");
    let parts: Vec<&str> = norm
        .split('/')
        .filter(|p| !p.is_empty() && *p != ".")
        .collect();
    if parts.is_empty() || parts.contains(&"..") {
        return Err(AppError::validation(format!("Invalid file path '{raw}'.")));
    }
    Ok(parts.join("/"))
}

fn guess_mime(path: &str) -> &'static str {
    let lower = path.to_ascii_lowercase();
    if lower.ends_with(".md") {
        "text/markdown"
    } else if lower.ends_with(".txt") {
        "text/plain"
    } else if lower.ends_with(".json") {
        "application/json"
    } else if lower.ends_with(".csv") {
        "text/csv"
    } else if lower.ends_with(".pdf") {
        "application/pdf"
    } else if lower.ends_with(".docx") {
        "application/vnd.openxmlformats-officedocument.wordprocessingml.document"
    } else if lower.ends_with(".png") {
        "image/png"
    } else if lower.ends_with(".jpg") || lower.ends_with(".jpeg") {
        "image/jpeg"
    } else {
        "application/octet-stream"
    }
}
