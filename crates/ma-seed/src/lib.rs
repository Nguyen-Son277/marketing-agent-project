//! Idempotent seeding for global agent/skill catalogs and company workspace provisioning.

pub mod agents;
pub mod knowledge;
pub mod skills;

use std::collections::HashSet;
use std::fs;
use std::path::Path;

use ma_core::{sha256_hex, AppResult, KB_CATEGORY_CODES};
use ma_db::repos::auth::CreateUserInput;
use ma_db::repos::knowledge::{ChunkInput, UpsertDocumentInput};
use ma_db::repos::team::{UpdatePresetPatch, UpsertAgentDefInput, UpsertSkillInput};
use ma_db::{CompanyRecord, PublicUser, Repos};

use crate::agents::{expand_knowledge_read, AGENT_DEF_SEEDS};
use crate::knowledge::DEMO_KB_DOCUMENTS;
use crate::skills::all_skill_seeds;

/// Summary returned by [`seed_catalog`].
#[derive(Debug, Clone)]
pub struct SeedCatalogResult {
    pub agent_defs: usize,
    pub skills: usize,
}

/// Options for provisioning a company workspace via [`seed_company`].
#[derive(Debug, Clone)]
pub struct SeedCompanyOptions {
    pub company_name: String,
    pub owner_email: Option<String>,
    pub owner_password: Option<String>,
    pub owner_name: Option<String>,
    pub with_demo_knowledge: bool,
    pub kb_root: Option<std::path::PathBuf>,
}

/// Summary returned by [`seed_company`].
#[derive(Debug, Clone)]
pub struct SeedCompanyResult {
    pub company: CompanyRecord,
    pub owner: Option<PublicUser>,
    pub presets: usize,
    pub acl_entries: usize,
    pub documents: usize,
}

/// Summary returned by [`sync_company_defaults`] and [`sync_all_companies_defaults`].
#[derive(Debug, Clone)]
pub struct SyncCompanyResult {
    pub company_id: String,
    pub company_name: String,
    pub presets_created: usize,
    pub skills_added: usize,
    pub tools_added: usize,
    pub acl_entries_added: usize,
}

/// Installs or repairs the global catalog (11 built-in agents + 39 built-in/SEO skills).
pub fn seed_catalog(repos: &Repos) -> AppResult<SeedCatalogResult> {
    let skills = all_skill_seeds();
    for skill in &skills {
        repos.team.upsert_skill(UpsertSkillInput {
            name: skill.name.clone(),
            description: skill.description.clone(),
            category: skill.category.clone(),
            body_md: skill.body_md.clone(),
        })?;
    }

    for def in AGENT_DEF_SEEDS {
        repos.team.upsert_agent_def(UpsertAgentDefInput {
            role: def.role.to_string(),
            name: def.name.to_string(),
            description: def.description.to_string(),
            system_prompt: def.base_prompt.to_string(),
            default_skills: def
                .default_skills
                .iter()
                .map(|s| (*s).to_string())
                .collect(),
            default_tools: def.default_tools.iter().map(|s| (*s).to_string()).collect(),
            is_leader: def.is_leader,
        })?;
    }

    Ok(SeedCatalogResult {
        agent_defs: AGENT_DEF_SEEDS.len(),
        skills: skills.len(),
    })
}

/// Initializes agent presets and default knowledge ACL rows for an existing company.
pub fn provision_company_defaults(repos: &Repos, company_id: &str) -> AppResult<(usize, usize)> {
    let presets = repos.team.ensure_presets_for_company(company_id)?;
    let mut acl_entries = 0usize;

    for def in AGENT_DEF_SEEDS {
        let Some(agent_def) = repos.team.find_agent_def_by_role(def.role)? else {
            continue;
        };
        if let Some(preset) = repos.team.find_preset(company_id, &agent_def.id)? {
            if preset.tier != def.tier {
                repos.team.update_preset(
                    company_id,
                    &agent_def.id,
                    UpdatePresetPatch {
                        tier: Some(def.tier.to_string()),
                        ..Default::default()
                    },
                )?;
            }
        }
        let readable: HashSet<String> =
            expand_knowledge_read(def.knowledge_read, KB_CATEGORY_CODES)
                .into_iter()
                .collect();
        let writable: HashSet<&str> = def.knowledge_write.iter().copied().collect();
        let entries: Vec<(String, bool, bool)> = KB_CATEGORY_CODES
            .iter()
            .map(|cat| {
                (
                    (*cat).to_string(),
                    readable.contains(*cat),
                    writable.contains(*cat),
                )
            })
            .collect();
        repos
            .team
            .set_knowledge_acl(company_id, &agent_def.id, &entries)?;
        acl_entries += entries.len();
    }

    Ok((presets.len(), acl_entries))
}

/// Additively syncs missing presets, newly introduced default skills/tools, and missing KB ACL rows
/// for an existing company without overwriting custom models, prompts, ACLs, or extra grants.
pub fn sync_company_defaults(
    repos: &Repos,
    company_id: &str,
    company_name: &str,
) -> AppResult<SyncCompanyResult> {
    let (presets_created, skills_added, tools_added) =
        repos.team.sync_default_grants_for_company(company_id)?;
    let mut acl_entries_added = 0usize;

    for def in AGENT_DEF_SEEDS {
        let Some(agent_def) = repos.team.find_agent_def_by_role(def.role)? else {
            continue;
        };
        if !repos
            .team
            .list_knowledge_acl(company_id, &agent_def.id)?
            .is_empty()
        {
            continue;
        }
        let readable: HashSet<String> =
            expand_knowledge_read(def.knowledge_read, KB_CATEGORY_CODES)
                .into_iter()
                .collect();
        let writable: HashSet<&str> = def.knowledge_write.iter().copied().collect();
        let entries: Vec<(String, bool, bool)> = KB_CATEGORY_CODES
            .iter()
            .map(|cat| {
                (
                    (*cat).to_string(),
                    readable.contains(*cat),
                    writable.contains(*cat),
                )
            })
            .collect();
        repos
            .team
            .set_knowledge_acl(company_id, &agent_def.id, &entries)?;
        acl_entries_added += entries.len();
    }

    Ok(SyncCompanyResult {
        company_id: company_id.to_string(),
        company_name: company_name.to_string(),
        presets_created,
        skills_added,
        tools_added,
        acl_entries_added,
    })
}

/// Runs [`sync_company_defaults`] across every existing company workspace in the database.
pub fn sync_all_companies_defaults(repos: &Repos) -> AppResult<Vec<SyncCompanyResult>> {
    let companies = repos.auth.list_all_companies()?;
    let mut results = Vec::with_capacity(companies.len());
    for company in companies {
        results.push(sync_company_defaults(repos, &company.id, &company.name)?);
    }
    Ok(results)
}

/// Creates or repairs a company, optional owner user, presets, ACL matrix, and optional demo KB.
pub fn seed_company(repos: &Repos, options: SeedCompanyOptions) -> AppResult<SeedCompanyResult> {
    let slug = ma_core::slugify(&options.company_name);
    let mut owner: Option<PublicUser> = None;

    let owner_user_id = if let (Some(email), Some(password)) = (
        options.owner_email.as_deref(),
        options.owner_password.as_deref(),
    ) {
        let user = match repos.auth.find_user_by_email(email)? {
            Some(existing) => existing,
            None => repos.auth.create_user(CreateUserInput {
                email: email.to_string(),
                password: password.to_string(),
                name: options
                    .owner_name
                    .clone()
                    .unwrap_or_else(|| "Owner".to_string()),
                is_admin: false,
                approval_status: "approved".to_string(),
                account_type: "user".to_string(),
                must_change_password: false,
            })?,
        };
        owner = Some(PublicUser::from(&user));
        Some(user.id)
    } else {
        None
    };

    let company = match repos.auth.find_company_by_slug(&slug)? {
        Some(existing) => {
            if let Some(ref uid) = owner_user_id {
                repos.auth.add_membership(&existing.id, uid, "owner")?;
            }
            existing
        }
        None => {
            let uid = owner_user_id.as_deref().unwrap_or("");
            if uid.is_empty() {
                repos
                    .auth
                    .create_company_standalone(&options.company_name)?
            } else {
                repos.auth.create_company(&options.company_name, uid)?
            }
        }
    };

    let (presets, acl_entries) = provision_company_defaults(repos, &company.id)?;

    let mut documents = 0usize;
    if options.with_demo_knowledge {
        let kb_dir = options
            .kb_root
            .as_ref()
            .map(|root| root.join(&company.slug).join("kb"));
        documents = seed_knowledge(repos, &company.id, kb_dir.as_deref())?;
    }

    Ok(SeedCompanyResult {
        company,
        owner,
        presets,
        acl_entries,
        documents,
    })
}

/// Seeds sample Markdown documents both on disk (when `kb_dir` is provided) and into SQLite.
pub fn seed_knowledge(repos: &Repos, company_id: &str, kb_dir: Option<&Path>) -> AppResult<usize> {
    let mut count = 0usize;
    for doc in DEMO_KB_DOCUMENTS {
        if let Some(dir) = kb_dir {
            let target = dir.join(doc.path);
            if let Some(parent) = target.parent() {
                let _ = fs::create_dir_all(parent);
            }
            let frontmatter = format!(
                "---\ntitle: {}\ncategory: {}\ntags: [{}]\n---\n\n{}",
                doc.title,
                doc.category,
                doc.tags.join(", "),
                doc.content
            );
            let _ = fs::write(&target, frontmatter);
        }

        let checksum = sha256_hex(doc.content);
        if let Some(existing) = repos.knowledge.find_document(company_id, doc.path)? {
            if existing.checksum == checksum {
                continue;
            }
        }

        repos.knowledge.upsert_document_and_chunks(
            UpsertDocumentInput {
                company_id: company_id.to_string(),
                path: doc.path.to_string(),
                title: doc.title.to_string(),
                category: doc.category.to_string(),
                tags: doc.tags.iter().map(|s| (*s).to_string()).collect(),
                content: doc.content.to_string(),
                source: "seed".to_string(),
                created_by: None,
                original_name: None,
                mime_type: None,
                size_bytes: None,
                storage_key: None,
                original_checksum: None,
                image_product: None,
                image_brand: None,
                image_description: None,
                image_analysis_status: None,
            },
            &[ChunkInput {
                ordinal: 0,
                text: doc.content.to_string(),
                heading_path: Some(doc.title.to_string()),
                tokens: doc.content.chars().count().div_ceil(4) as i64,
                section_id: None,
                category: Some(doc.category.to_string()),
            }],
        )?;
        count += 1;
    }
    Ok(count)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seeds_catalog_and_company_idempotently() {
        let repos = Repos::open(":memory:", "test-secret-key-at-least-16-chars").expect("open db");
        let cat = seed_catalog(&repos).expect("seed catalog");
        assert_eq!(cat.agent_defs, 11);
        assert_eq!(cat.skills, 39);

        let seeded = seed_company(
            &repos,
            SeedCompanyOptions {
                company_name: "Công ty Demo".to_string(),
                owner_email: Some("owner@demo.vn".to_string()),
                owner_password: Some("super-secret-pass".to_string()),
                owner_name: Some("Demo Owner".to_string()),
                with_demo_knowledge: true,
                kb_root: None,
            },
        )
        .expect("seed company");

        assert_eq!(seeded.presets, 11);
        assert_eq!(seeded.acl_entries, 66);
        assert_eq!(seeded.documents, DEMO_KB_DOCUMENTS.len());

        // Re-running is idempotent and inserts zero duplicate docs.
        let again = seed_company(
            &repos,
            SeedCompanyOptions {
                company_name: "Công ty Demo".to_string(),
                owner_email: Some("owner@demo.vn".to_string()),
                owner_password: Some("super-secret-pass".to_string()),
                owner_name: Some("Demo Owner".to_string()),
                with_demo_knowledge: true,
                kb_root: None,
            },
        )
        .expect("re-seed company");
        assert_eq!(again.documents, 0);

        // Verify FTS5 search respects tenant & ACL.
        let leader = repos
            .team
            .resolve_agent(&seeded.company.id, "marketing-leader")
            .expect("resolve leader");
        let hits = repos
            .knowledge
            .lexical_search(
                &seeded.company.id,
                &leader.knowledge_read,
                "Sapa Digital",
                5,
            )
            .expect("fts search");
        assert!(!hits.is_empty());

        // Simulate an older preset missing newly added defaults while carrying a custom skill.
        let leader_def = repos
            .team
            .find_agent_def_by_role("marketing-leader")
            .unwrap()
            .unwrap();
        let leader_preset = repos
            .team
            .find_preset(&seeded.company.id, &leader_def.id)
            .unwrap()
            .unwrap();
        repos
            .team
            .set_preset_skills(
                &leader_preset.id,
                &seeded.company.id,
                &[
                    "brief-intake".to_string(),
                    "custom-company-skill".to_string(),
                ],
            )
            .unwrap();
        repos
            .team
            .set_preset_tools(
                &leader_preset.id,
                &seeded.company.id,
                &["kb_read".to_string()],
            )
            .unwrap();

        let synced = sync_all_companies_defaults(&repos).expect("sync defaults");
        assert_eq!(synced.len(), 1);
        assert!(synced[0].skills_added > 0);
        assert!(synced[0].tools_added > 0);

        let skills_after = repos
            .team
            .list_preset_skill_names(&leader_preset.id)
            .unwrap();
        assert!(skills_after.contains(&"custom-company-skill".to_string()));
        assert!(skills_after.contains(&"seo-editorial-tracker".to_string()));
        let tools_after = repos
            .team
            .list_preset_tool_names(&leader_preset.id)
            .unwrap();
        assert!(tools_after.contains(&"content_tracker_read".to_string()));

        // Re-running sync is idempotent (0 additions).
        let second = sync_all_companies_defaults(&repos).expect("sync again");
        assert_eq!(second[0].presets_created, 0);
        assert_eq!(second[0].skills_added, 0);
        assert_eq!(second[0].tools_added, 0);
        assert_eq!(second[0].acl_entries_added, 0);
    }
}
