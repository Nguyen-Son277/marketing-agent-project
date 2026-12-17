//! Agent definitions, per-company agent presets, skills, tool grants, and knowledge ACL repository.

use std::collections::HashSet;

use rusqlite::{params, OptionalExtension};

use ma_core::{new_id, now_iso, AppError, AppResult, KB_CATEGORY_CODES};

use crate::database::{map_sqlite_err, Database};
use crate::models::{
    AgentDefRecord, AgentPresetRecord, AgentSkillRecord, KbAclRecord, LlmModelRecord,
    LlmProviderRecord, ResolvedAgent, SkillReference,
};

/// Input payload for upserting a global built-in agent definition.
#[derive(Debug, Clone)]
pub struct UpsertAgentDefInput {
    pub role: String,
    pub name: String,
    pub description: String,
    pub system_prompt: String,
    pub default_skills: Vec<String>,
    pub default_tools: Vec<String>,
    pub is_leader: bool,
}

/// Input payload for upserting a global built-in skill.
#[derive(Debug, Clone)]
pub struct UpsertSkillInput {
    pub name: String,
    pub description: String,
    pub category: String,
    pub body_md: String,
}

/// Patch payload for updating an agent preset's company-specific settings.
#[derive(Debug, Clone, Default)]
pub struct UpdatePresetPatch {
    pub display_name: Option<Option<String>>,
    pub enabled: Option<bool>,
    pub model_fk: Option<Option<String>>,
    pub tier: Option<String>,
    pub reasoning_effort: Option<Option<String>>,
    pub max_tokens: Option<Option<i64>>,
    pub context_budget_tokens: Option<i64>,
    pub system_prompt_override: Option<Option<String>>,
    pub require_approval: Option<bool>,
}

/// Repository managing `agent_defs`, `agent_presets`, `agent_skills`, grants, and `kb_acl`.
#[derive(Clone)]
pub struct TeamRepo {
    db: Database,
}

impl TeamRepo {
    /// Creates a new `TeamRepo` backed by `db`.
    pub fn new(db: Database) -> Self {
        Self { db }
    }

    /// Upserts a global agent definition keyed by `role`.
    pub fn upsert_agent_def(&self, input: UpsertAgentDefInput) -> AppResult<AgentDefRecord> {
        let skills_json = serde_json::to_string(&input.default_skills)
            .map_err(|e| AppError::internal(e.to_string()))?;
        let tools_json = serde_json::to_string(&input.default_tools)
            .map_err(|e| AppError::internal(e.to_string()))?;
        let now = now_iso();
        let id = format!("def_{}", input.role);

        self.db.with_conn(|conn| {
            conn.execute(
                "INSERT INTO agent_defs (id, role, name, description, system_prompt, default_skills_json, default_tools_json, is_leader, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
                 ON CONFLICT (role) DO UPDATE SET
                   name = excluded.name,
                   description = excluded.description,
                   system_prompt = excluded.system_prompt,
                   default_skills_json = excluded.default_skills_json,
                   default_tools_json = excluded.default_tools_json,
                   is_leader = excluded.is_leader",
                params![
                    id,
                    input.role,
                    input.name,
                    input.description,
                    input.system_prompt,
                    skills_json,
                    tools_json,
                    if input.is_leader { 1 } else { 0 },
                    now
                ],
            )
            .map_err(map_sqlite_err)?;
            Ok(())
        })?;

        self.find_agent_def_by_role(&input.role)?
            .ok_or_else(|| AppError::internal("Upserted agent_def not found."))
    }

    /// Upserts a global built-in skill keyed by `name`.
    pub fn upsert_skill(&self, input: UpsertSkillInput) -> AppResult<AgentSkillRecord> {
        let now = now_iso();
        let id = format!("skl_{}", input.name);
        self.db.with_conn(|conn| {
            conn.execute(
                "INSERT INTO agent_skills (id, name, description, category, body_md, origin, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, 'builtin', ?6)
                 ON CONFLICT (name) DO UPDATE SET
                   description = excluded.description,
                   category = excluded.category,
                   body_md = excluded.body_md",
                params![id, input.name, input.description, input.category, input.body_md, now],
            )
            .map_err(map_sqlite_err)?;
            Ok(())
        })?;
        self.find_skill_by_name(&input.name)?
            .ok_or_else(|| AppError::internal("Upserted skill not found."))
    }

    /// Lists all global agent definitions ordered with leader first.
    pub fn list_agent_defs(&self) -> AppResult<Vec<AgentDefRecord>> {
        self.db.with_conn(|conn| {
            let mut stmt = conn
                .prepare(
                    "SELECT id, role, name, description, system_prompt, default_skills_json,
                            default_tools_json, is_leader, created_at
                       FROM agent_defs
                      ORDER BY is_leader DESC, created_at ASC, role ASC",
                )
                .map_err(map_sqlite_err)?;
            let rows = stmt
                .query_map([], row_to_agent_def)
                .map_err(map_sqlite_err)?;
            let mut out = Vec::new();
            for r in rows {
                out.push(r.map_err(map_sqlite_err)?);
            }
            Ok(out)
        })
    }

    /// Finds an agent definition by its unique `role` slug.
    pub fn find_agent_def_by_role(&self, role: &str) -> AppResult<Option<AgentDefRecord>> {
        self.db.with_conn(|conn| {
            conn.query_row(
                "SELECT id, role, name, description, system_prompt, default_skills_json,
                        default_tools_json, is_leader, created_at
                   FROM agent_defs WHERE role = ?1",
                [role],
                row_to_agent_def,
            )
            .optional()
            .map_err(map_sqlite_err)
        })
    }

    /// Finds an agent definition by primary key ID.
    pub fn find_agent_def_by_id(&self, id: &str) -> AppResult<Option<AgentDefRecord>> {
        self.db.with_conn(|conn| {
            conn.query_row(
                "SELECT id, role, name, description, system_prompt, default_skills_json,
                        default_tools_json, is_leader, created_at
                   FROM agent_defs WHERE id = ?1",
                [id],
                row_to_agent_def,
            )
            .optional()
            .map_err(map_sqlite_err)
        })
    }

    /// Lists all global built-in skills ordered by category and name.
    pub fn list_skills(&self) -> AppResult<Vec<AgentSkillRecord>> {
        self.db.with_conn(|conn| {
            let mut stmt = conn
                .prepare(
                    "SELECT id, name, description, category, body_md, origin
                       FROM agent_skills ORDER BY category ASC, name ASC",
                )
                .map_err(map_sqlite_err)?;
            let rows = stmt.query_map([], row_to_skill).map_err(map_sqlite_err)?;
            let mut out = Vec::new();
            for r in rows {
                out.push(r.map_err(map_sqlite_err)?);
            }
            Ok(out)
        })
    }

    /// Finds a built-in skill by name.
    pub fn find_skill_by_name(&self, name: &str) -> AppResult<Option<AgentSkillRecord>> {
        self.db.with_conn(|conn| {
            conn.query_row(
                "SELECT id, name, description, category, body_md, origin
                   FROM agent_skills WHERE name = ?1",
                [name],
                row_to_skill,
            )
            .optional()
            .map_err(map_sqlite_err)
        })
    }

    /// Ensures every global `agent_def` has a company preset, default skills, and default tools.
    pub fn ensure_presets_for_company(
        &self,
        company_id: &str,
    ) -> AppResult<Vec<AgentPresetRecord>> {
        let defs = self.list_agent_defs()?;
        let now = now_iso();
        self.db.transaction(|conn| {
            for def in &defs {
                let existing: Option<String> = conn
                    .query_row(
                        "SELECT id FROM agent_presets WHERE company_id = ?1 AND agent_def_id = ?2",
                        params![company_id, def.id],
                        |r| r.get(0),
                    )
                    .optional()
                    .map_err(map_sqlite_err)?;

                if existing.is_none() {
                    let preset_id = new_id();
                    let tier = match def.role.as_str() {
                        "marketing-leader" | "paid-media" | "analytics" => "deep",
                        _ => "standard",
                    };
                    conn.execute(
                        "INSERT INTO agent_presets
                           (id, company_id, agent_def_id, display_name, enabled, model_fk, tier,
                            context_budget_tokens, require_approval, created_at)
                         VALUES (?1, ?2, ?3, NULL, 1, NULL, ?4, 60000, 1, ?5)",
                        params![preset_id, company_id, def.id, tier, now],
                    )
                    .map_err(map_sqlite_err)?;

                    let default_skills: Vec<String> =
                        serde_json::from_str(&def.default_skills_json).unwrap_or_default();
                    for skill in default_skills {
                        conn.execute(
                            "INSERT OR IGNORE INTO agent_preset_skills (preset_id, company_id, skill_name)
                             VALUES (?1, ?2, ?3)",
                            params![preset_id, company_id, skill],
                        )
                        .map_err(map_sqlite_err)?;
                    }

                    let default_tools: Vec<String> =
                        serde_json::from_str(&def.default_tools_json).unwrap_or_default();
                    for tool in default_tools {
                        conn.execute(
                            "INSERT OR IGNORE INTO agent_preset_tools (preset_id, company_id, tool_name)
                             VALUES (?1, ?2, ?3)",
                            params![preset_id, company_id, tool],
                        )
                        .map_err(map_sqlite_err)?;
                    }
                }
            }
            Ok(())
        })?;
        self.list_presets(company_id)
    }

    /// Lists all agent presets configured for `company_id`.
    pub fn list_presets(&self, company_id: &str) -> AppResult<Vec<AgentPresetRecord>> {
        self.db.with_conn(|conn| {
            let mut stmt = conn
                .prepare(
                    "SELECT id, company_id, agent_def_id, display_name, enabled, model_fk, tier,
                            reasoning_effort, max_tokens, context_budget_tokens,
                            system_prompt_override, require_approval
                       FROM agent_presets WHERE company_id = ?1",
                )
                .map_err(map_sqlite_err)?;
            let rows = stmt
                .query_map([company_id], row_to_preset)
                .map_err(map_sqlite_err)?;
            let mut out = Vec::new();
            for r in rows {
                out.push(r.map_err(map_sqlite_err)?);
            }
            Ok(out)
        })
    }

    /// Finds a specific agent preset for `(company_id, agent_def_id)`.
    pub fn find_preset(
        &self,
        company_id: &str,
        agent_def_id: &str,
    ) -> AppResult<Option<AgentPresetRecord>> {
        self.db.with_conn(|conn| {
            conn.query_row(
                "SELECT id, company_id, agent_def_id, display_name, enabled, model_fk, tier,
                        reasoning_effort, max_tokens, context_budget_tokens,
                        system_prompt_override, require_approval
                   FROM agent_presets WHERE company_id = ?1 AND agent_def_id = ?2",
                params![company_id, agent_def_id],
                row_to_preset,
            )
            .optional()
            .map_err(map_sqlite_err)
        })
    }

    /// Applies partial updates to an agent preset.
    pub fn update_preset(
        &self,
        company_id: &str,
        agent_def_id: &str,
        patch: UpdatePresetPatch,
    ) -> AppResult<AgentPresetRecord> {
        let current = self
            .find_preset(company_id, agent_def_id)?
            .ok_or_else(|| AppError::not_found("Agent preset not found."))?;
        let display_name = patch.display_name.unwrap_or(current.display_name);
        let enabled = patch.enabled.unwrap_or(current.enabled);
        let model_fk = patch.model_fk.unwrap_or(current.model_fk);
        let tier = patch.tier.unwrap_or(current.tier);
        let reasoning_effort = patch.reasoning_effort.unwrap_or(current.reasoning_effort);
        let max_tokens = patch.max_tokens.unwrap_or(current.max_tokens);
        let context_budget_tokens = patch
            .context_budget_tokens
            .unwrap_or(current.context_budget_tokens);
        let system_prompt_override = patch
            .system_prompt_override
            .unwrap_or(current.system_prompt_override);
        let require_approval = patch.require_approval.unwrap_or(current.require_approval);

        self.db.with_conn(|conn| {
            conn.execute(
                "UPDATE agent_presets
                    SET display_name = ?1, enabled = ?2, model_fk = ?3, tier = ?4,
                        reasoning_effort = ?5, max_tokens = ?6, context_budget_tokens = ?7,
                        system_prompt_override = ?8, require_approval = ?9
                  WHERE company_id = ?10 AND agent_def_id = ?11",
                params![
                    display_name,
                    if enabled { 1 } else { 0 },
                    model_fk,
                    tier,
                    reasoning_effort,
                    max_tokens,
                    context_budget_tokens,
                    system_prompt_override,
                    if require_approval { 1 } else { 0 },
                    company_id,
                    agent_def_id
                ],
            )
            .map_err(map_sqlite_err)?;
            Ok(())
        })?;

        self.find_preset(company_id, agent_def_id)?
            .ok_or_else(|| AppError::not_found("Agent preset not found."))
    }

    /// Replaces the granted skill list for a preset.
    pub fn set_preset_skills(
        &self,
        preset_id: &str,
        company_id: &str,
        skills: &[String],
    ) -> AppResult<()> {
        self.db.transaction(|conn| {
            conn.execute(
                "DELETE FROM agent_preset_skills WHERE preset_id = ?1 AND company_id = ?2",
                params![preset_id, company_id],
            )
            .map_err(map_sqlite_err)?;
            let mut seen = HashSet::new();
            for skill in skills {
                if seen.insert(skill.as_str()) {
                    conn.execute(
                        "INSERT INTO agent_preset_skills (preset_id, company_id, skill_name)
                         VALUES (?1, ?2, ?3)",
                        params![preset_id, company_id, skill],
                    )
                    .map_err(map_sqlite_err)?;
                }
            }
            Ok(())
        })
    }

    /// Replaces the granted tool list for a preset.
    pub fn set_preset_tools(
        &self,
        preset_id: &str,
        company_id: &str,
        tools: &[String],
    ) -> AppResult<()> {
        self.db.transaction(|conn| {
            conn.execute(
                "DELETE FROM agent_preset_tools WHERE preset_id = ?1 AND company_id = ?2",
                params![preset_id, company_id],
            )
            .map_err(map_sqlite_err)?;
            let mut seen = HashSet::new();
            for tool in tools {
                if seen.insert(tool.as_str()) {
                    conn.execute(
                        "INSERT INTO agent_preset_tools (preset_id, company_id, tool_name)
                         VALUES (?1, ?2, ?3)",
                        params![preset_id, company_id, tool],
                    )
                    .map_err(map_sqlite_err)?;
                }
            }
            Ok(())
        })
    }

    /// Grants a single tool to all matching roles within a company (idempotent).
    pub fn grant_tools_to_roles(
        &self,
        company_id: &str,
        roles: &[&str],
        tools: &[&str],
    ) -> AppResult<()> {
        self.db.transaction(|conn| {
            for role in roles {
                let preset_id: Option<String> = conn
                    .query_row(
                        "SELECT p.id FROM agent_presets p
                           JOIN agent_defs d ON d.id = p.agent_def_id
                          WHERE p.company_id = ?1 AND d.role = ?2",
                        params![company_id, role],
                        |r| r.get(0),
                    )
                    .optional()
                    .map_err(map_sqlite_err)?;
                if let Some(pid) = preset_id {
                    for tool in tools {
                        conn.execute(
                            "INSERT OR IGNORE INTO agent_preset_tools (preset_id, company_id, tool_name)
                             VALUES (?1, ?2, ?3)",
                            params![pid, company_id, tool],
                        )
                        .map_err(map_sqlite_err)?;
                    }
                }
            }
            Ok(())
        })
    }

    /// Additively ensures missing presets and inserts any newly added default skills/tools
    /// from `agent_defs` into `company_id` without removing existing customizations or models.
    pub fn sync_default_grants_for_company(
        &self,
        company_id: &str,
    ) -> AppResult<(usize, usize, usize)> {
        let before = self.list_presets(company_id)?.len();
        let after_presets = self.ensure_presets_for_company(company_id)?;
        let presets_created = after_presets.len().saturating_sub(before);
        let defs = self.list_agent_defs()?;

        let mut skills_added = 0usize;
        let mut tools_added = 0usize;
        self.db.transaction(|conn| {
            for def in &defs {
                let Some(preset_id) = conn
                    .query_row(
                        "SELECT id FROM agent_presets WHERE company_id = ?1 AND agent_def_id = ?2",
                        params![company_id, def.id],
                        |r| r.get::<_, String>(0),
                    )
                    .optional()
                    .map_err(map_sqlite_err)?
                else {
                    continue;
                };

                let default_skills: Vec<String> =
                    serde_json::from_str(&def.default_skills_json).unwrap_or_default();
                for skill in default_skills {
                    let n = conn
                        .execute(
                            "INSERT OR IGNORE INTO agent_preset_skills (preset_id, company_id, skill_name)
                             VALUES (?1, ?2, ?3)",
                            params![preset_id, company_id, skill],
                        )
                        .map_err(map_sqlite_err)?;
                    skills_added += n;
                }

                let default_tools: Vec<String> =
                    serde_json::from_str(&def.default_tools_json).unwrap_or_default();
                for tool in default_tools {
                    let n = conn
                        .execute(
                            "INSERT OR IGNORE INTO agent_preset_tools (preset_id, company_id, tool_name)
                             VALUES (?1, ?2, ?3)",
                            params![preset_id, company_id, tool],
                        )
                        .map_err(map_sqlite_err)?;
                    tools_added += n;
                }
            }
            Ok(())
        })?;

        Ok((presets_created, skills_added, tools_added))
    }

    /// Lists granted skill names for a preset.
    pub fn list_preset_skill_names(&self, preset_id: &str) -> AppResult<Vec<String>> {
        self.db.with_conn(|conn| {
            let mut stmt = conn
                .prepare("SELECT skill_name FROM agent_preset_skills WHERE preset_id = ?1 ORDER BY skill_name ASC")
                .map_err(map_sqlite_err)?;
            let rows = stmt
                .query_map([preset_id], |r| r.get::<_, String>(0))
                .map_err(map_sqlite_err)?;
            let mut out = Vec::new();
            for r in rows {
                out.push(r.map_err(map_sqlite_err)?);
            }
            Ok(out)
        })
    }

    /// Lists granted tool names for a preset.
    pub fn list_preset_tool_names(&self, preset_id: &str) -> AppResult<Vec<String>> {
        self.db.with_conn(|conn| {
            let mut stmt = conn
                .prepare("SELECT tool_name FROM agent_preset_tools WHERE preset_id = ?1 ORDER BY tool_name ASC")
                .map_err(map_sqlite_err)?;
            let rows = stmt
                .query_map([preset_id], |r| r.get::<_, String>(0))
                .map_err(map_sqlite_err)?;
            let mut out = Vec::new();
            for r in rows {
                out.push(r.map_err(map_sqlite_err)?);
            }
            Ok(out)
        })
    }

    /// Replaces the `kb_acl` read/write matrix for `(company_id, agent_def_id)`.
    pub fn set_knowledge_acl(
        &self,
        company_id: &str,
        agent_def_id: &str,
        entries: &[(String, bool, bool)],
    ) -> AppResult<()> {
        self.db.transaction(|conn| {
            for (category, can_read, can_write) in entries {
                conn.execute(
                    "INSERT INTO kb_acl (company_id, category, agent_def_id, can_read, can_write)
                     VALUES (?1, ?2, ?3, ?4, ?5)
                     ON CONFLICT (company_id, category, agent_def_id) DO UPDATE SET
                       can_read = excluded.can_read,
                       can_write = excluded.can_write",
                    params![
                        company_id,
                        category,
                        agent_def_id,
                        if *can_read { 1 } else { 0 },
                        if *can_write { 1 } else { 0 }
                    ],
                )
                .map_err(map_sqlite_err)?;
            }
            Ok(())
        })
    }

    /// Lists all `kb_acl` entries for an agent within a company.
    pub fn list_knowledge_acl(
        &self,
        company_id: &str,
        agent_def_id: &str,
    ) -> AppResult<Vec<KbAclRecord>> {
        self.db.with_conn(|conn| {
            let mut stmt = conn
                .prepare(
                    "SELECT company_id, category, agent_def_id, can_read, can_write
                       FROM kb_acl
                      WHERE company_id = ?1 AND agent_def_id = ?2
                      ORDER BY category ASC",
                )
                .map_err(map_sqlite_err)?;
            let rows = stmt
                .query_map(params![company_id, agent_def_id], |r| {
                    Ok(KbAclRecord {
                        company_id: r.get(0)?,
                        category: r.get(1)?,
                        agent_def_id: r.get(2)?,
                        can_read: r.get::<_, i64>(3)? == 1,
                        can_write: r.get::<_, i64>(4)? == 1,
                    })
                })
                .map_err(map_sqlite_err)?;
            let mut out = Vec::new();
            for r in rows {
                out.push(r.map_err(map_sqlite_err)?);
            }
            Ok(out)
        })
    }

    /// Resolves a company agent's complete runtime profile (definition, preset, model,
    /// provider, published/built-in skills with attached reference files, tools, and KB ACLs).
    pub fn resolve_agent(&self, company_id: &str, role: &str) -> AppResult<ResolvedAgent> {
        let def = self
            .find_agent_def_by_role(role)?
            .ok_or_else(|| AppError::not_found(format!("Unknown agent role '{role}'.")))?;
        let preset = match self.find_preset(company_id, &def.id)? {
            Some(p) => p,
            None => {
                self.ensure_presets_for_company(company_id)?;
                self.find_preset(company_id, &def.id)?
                    .ok_or_else(|| AppError::not_found("Agent preset not found."))?
            }
        };

        let skill_names = self.list_preset_skill_names(&preset.id)?;
        let tool_names = self.list_preset_tool_names(&preset.id)?;
        let acl = self.list_knowledge_acl(company_id, &def.id)?;

        let mut knowledge_read = Vec::new();
        let mut knowledge_write = Vec::new();
        for entry in acl {
            if entry.can_read {
                knowledge_read.push(entry.category.clone());
            }
            if entry.can_write {
                knowledge_write.push(entry.category);
            }
        }
        if knowledge_read.is_empty() && def.is_leader {
            knowledge_read = KB_CATEGORY_CODES.iter().map(|s| (*s).to_string()).collect();
        }

        // Resolve skills incorporating company_skills overrides (published snapshots & references).
        let skills = self.resolve_company_skills(company_id, &skill_names)?;

        // Resolve explicit model or tier route if configured.
        let (model, provider) = self.resolve_preset_model_and_provider(company_id, &preset)?;

        let display_name = preset
            .display_name
            .clone()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| def.name.clone());

        Ok(ResolvedAgent {
            company_id: company_id.to_string(),
            role: def.role.clone(),
            display_name,
            agent_def: def,
            preset,
            model,
            provider,
            skills,
            tool_names,
            knowledge_read,
            knowledge_write,
        })
    }

    /// Resolves skill definitions for `company_id`, applying any published company override
    /// from `company_skills` and hydrating attached `skill_files` references.
    fn resolve_company_skills(
        &self,
        company_id: &str,
        skill_names: &[String],
    ) -> AppResult<Vec<AgentSkillRecord>> {
        self.db.with_conn(|conn| {
            let mut out = Vec::new();
            for name in skill_names {
                // Check company_skills override first.
                let custom: Option<(Option<String>, i64)> = conn
                    .query_row(
                        "SELECT published, archived FROM company_skills WHERE company_id = ?1 AND name = ?2",
                        params![company_id, name],
                        |r| Ok((r.get(0)?, r.get(1)?)),
                    )
                    .optional()
                    .map_err(map_sqlite_err)?;

                if let Some((published_opt, archived)) = custom {
                    if archived == 1 {
                        continue;
                    }
                    if let Some(published_json) = published_opt {
                        if let Ok(parsed) = serde_json::from_str::<serde_json::Value>(&published_json)
                        {
                            let mut refs = Vec::new();
                            if let Some(files) = parsed.get("files").and_then(|v| v.as_array()) {
                                for f in files {
                                    let path = f
                                        .get("path")
                                        .and_then(|v| v.as_str())
                                        .unwrap_or("")
                                        .to_string();
                                    let hash = f.get("hash").and_then(|v| v.as_str()).unwrap_or("");
                                    if !path.is_empty() && !hash.is_empty() {
                                        if let Ok(Some(content)) = conn
                                            .query_row(
                                                "SELECT content FROM skill_files WHERE company_id = ?1 AND hash = ?2",
                                                params![company_id, hash],
                                                |r| r.get::<_, String>(0),
                                            )
                                            .optional()
                                        {
                                            refs.push(SkillReference { path, content });
                                        }
                                    }
                                }
                            }
                            out.push(AgentSkillRecord {
                                id: format!("cskl_{name}"),
                                name: name.clone(),
                                description: parsed
                                    .get("description")
                                    .and_then(|v| v.as_str())
                                    .unwrap_or("")
                                    .to_string(),
                                category: parsed
                                    .get("category")
                                    .and_then(|v| v.as_str())
                                    .unwrap_or("custom")
                                    .to_string(),
                                body_md: parsed
                                    .get("body")
                                    .or_else(|| parsed.get("bodyMd"))
                                    .and_then(|v| v.as_str())
                                    .unwrap_or("")
                                    .to_string(),
                                origin: "company".to_string(),
                                references: if refs.is_empty() { None } else { Some(refs) },
                            });
                            continue;
                        }
                    }
                }

                // Fallback to built-in `agent_skills`.
                if let Some(builtin) = conn
                    .query_row(
                        "SELECT id, name, description, category, body_md, origin
                           FROM agent_skills WHERE name = ?1",
                        [name],
                        row_to_skill,
                    )
                    .optional()
                    .map_err(map_sqlite_err)?
                {
                    out.push(builtin);
                }
            }
            Ok(out)
        })
    }

    fn resolve_preset_model_and_provider(
        &self,
        company_id: &str,
        preset: &AgentPresetRecord,
    ) -> AppResult<(Option<LlmModelRecord>, Option<LlmProviderRecord>)> {
        self.db.with_conn(|conn| {
            let model_fk = match &preset.model_fk {
                Some(id) => Some(id.clone()),
                None => conn
                    .query_row(
                        "SELECT model_fk FROM model_routes
                          WHERE company_id = ?1 AND agent_def_id = ?2 AND tier = ?3
                          ORDER BY priority ASC LIMIT 1",
                        params![company_id, preset.agent_def_id, preset.tier],
                        |r| r.get::<_, String>(0),
                    )
                    .optional()
                    .map_err(map_sqlite_err)?,
            };

            let Some(model_id_pk) = model_fk else {
                return Ok((None, None));
            };

            let model = conn
                .query_row(
                    "SELECT id, provider_id, model_id, label, context_window, max_output,
                            supports_tools, supports_vision, cost_in_per_mtok, cost_out_per_mtok, enabled
                       FROM llm_models WHERE id = ?1",
                    [model_id_pk.as_str()],
                    |r| {
                        Ok(LlmModelRecord {
                            id: r.get(0)?,
                            provider_id: r.get(1)?,
                            model_id: r.get(2)?,
                            label: r.get(3)?,
                            context_window: r.get(4)?,
                            max_output: r.get(5)?,
                            supports_tools: r.get::<_, i64>(6)? == 1,
                            supports_vision: r.get::<_, i64>(7)? == 1,
                            cost_in_per_mtok: r.get(8)?,
                            cost_out_per_mtok: r.get(9)?,
                            enabled: r.get::<_, i64>(10)? == 1,
                        })
                    },
                )
                .optional()
                .map_err(map_sqlite_err)?;

            let Some(model) = model else {
                return Ok((None, None));
            };

            let provider = conn
                .query_row(
                    "SELECT id, company_id, name, kind, base_url, key_usage_mode, extra_json, enabled, created_at
                       FROM llm_providers WHERE id = ?1",
                    [model.provider_id.as_str()],
                    |r| {
                        Ok(LlmProviderRecord {
                            id: r.get(0)?,
                            company_id: r.get(1)?,
                            name: r.get(2)?,
                            kind: r.get(3)?,
                            base_url: r.get(4)?,
                            key_usage_mode: r.get(5)?,
                            extra_json: r.get(6)?,
                            enabled: r.get::<_, i64>(7)? == 1,
                            created_at: r.get(8)?,
                        })
                    },
                )
                .optional()
                .map_err(map_sqlite_err)?;

            Ok((Some(model), provider))
        })
    }

    /* ------------------------------------------- company versioned skills */

    /// Lists all company-scoped versioned skill override rows.
    pub fn list_company_skills(&self, company_id: &str) -> AppResult<Vec<CompanySkillRow>> {
        self.db.with_conn(|conn| {
            let mut stmt = conn
                .prepare(
                    "SELECT name, revision, published, archived, draft, updated
                       FROM company_skills WHERE company_id = ?1 ORDER BY name ASC",
                )
                .map_err(map_sqlite_err)?;
            let rows = stmt
                .query_map([company_id], |r| {
                    Ok(CompanySkillRow {
                        name: r.get(0)?,
                        revision: r.get(1)?,
                        published: r.get(2)?,
                        archived: r.get::<_, i64>(3)? == 1,
                        draft: r.get(4)?,
                        updated: r.get(5)?,
                    })
                })
                .map_err(map_sqlite_err)?;
            let mut out = Vec::new();
            for r in rows {
                out.push(r.map_err(map_sqlite_err)?);
            }
            Ok(out)
        })
    }

    /// Upserts a company-scoped skill row with optimistic revision checking.
    #[allow(clippy::too_many_arguments)]
    pub fn upsert_company_skill(
        &self,
        company_id: &str,
        name: &str,
        expected_revision: i64,
        draft: Option<&str>,
        published: Option<&str>,
        archived: bool,
    ) -> AppResult<CompanySkillRow> {
        let now = now_iso();
        self.db.transaction(|conn| {
            let cur_rev: Option<i64> = conn
                .query_row(
                    "SELECT revision FROM company_skills WHERE company_id = ?1 AND name = ?2",
                    params![company_id, name],
                    |r| r.get(0),
                )
                .optional()
                .map_err(map_sqlite_err)?;
            if cur_rev.unwrap_or(0) != expected_revision {
                return Err(AppError::conflict(
                    "Skill has been modified concurrently. Please reload.",
                ));
            }
            let next_rev = expected_revision + 1;
            conn.execute(
                "INSERT INTO company_skills (company_id, name, revision, draft, published, archived, updated)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
                 ON CONFLICT(company_id, name) DO UPDATE SET
                   revision = excluded.revision,
                   draft = excluded.draft,
                   published = excluded.published,
                   archived = excluded.archived,
                   updated = excluded.updated",
                params![
                    company_id,
                    name,
                    next_rev,
                    draft,
                    published,
                    if archived { 1 } else { 0 },
                    now
                ],
            )
            .map_err(map_sqlite_err)?;
            Ok(CompanySkillRow {
                name: name.to_string(),
                revision: next_rev,
                published: published.map(str::to_string),
                archived,
                draft: draft.map(str::to_string),
                updated: now,
            })
        })
    }

    /// Lists raw JSON snapshots of published versions for a company skill (newest first).
    pub fn list_skill_versions(&self, company_id: &str, name: &str) -> AppResult<Vec<String>> {
        self.db.with_conn(|conn| {
            let mut stmt = conn
                .prepare(
                    "SELECT snapshot FROM skill_versions
                      WHERE company_id = ?1 AND name = ?2 ORDER BY rowid DESC",
                )
                .map_err(map_sqlite_err)?;
            let rows = stmt
                .query_map(params![company_id, name], |r| r.get(0))
                .map_err(map_sqlite_err)?;
            let mut out = Vec::new();
            for r in rows {
                out.push(r.map_err(map_sqlite_err)?);
            }
            Ok(out)
        })
    }

    /// Inserts an immutable published version snapshot into `skill_versions`.
    pub fn insert_skill_version(
        &self,
        company_id: &str,
        name: &str,
        version: &str,
        snapshot_json: &str,
    ) -> AppResult<()> {
        self.db.with_conn(|conn| {
            conn.execute(
                "INSERT INTO skill_versions (company_id, name, version, snapshot)
                 VALUES (?1, ?2, ?3, ?4)",
                params![company_id, name, version, snapshot_json],
            )
            .map_err(map_sqlite_err)?;
            Ok(())
        })
    }

    /// Stores a content-addressed skill attachment file in `skill_files`.
    pub fn upsert_skill_file(
        &self,
        company_id: &str,
        hash: &str,
        data_b64: &str,
        content: &str,
        mime: &str,
    ) -> AppResult<()> {
        self.db.with_conn(|conn| {
            conn.execute(
                "INSERT OR IGNORE INTO skill_files (company_id, hash, data, content, mime)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![company_id, hash, data_b64, content, mime],
            )
            .map_err(map_sqlite_err)?;
            Ok(())
        })
    }

    /// Fetches a content-addressed skill attachment file from `skill_files`.
    pub fn find_skill_file(&self, company_id: &str, hash: &str) -> AppResult<Option<SkillFileRow>> {
        self.db.with_conn(|conn| {
            conn.query_row(
                "SELECT content, data, mime FROM skill_files WHERE company_id = ?1 AND hash = ?2",
                params![company_id, hash],
                |r| {
                    Ok(SkillFileRow {
                        content: r.get(0)?,
                        data: r.get(1)?,
                        mime: r.get(2)?,
                    })
                },
            )
            .optional()
            .map_err(map_sqlite_err)
        })
    }

    /// Lists up to 50 recent skill test run JSON blobs for `(company_id, name)`.
    pub fn list_skill_test_runs(&self, company_id: &str, name: &str) -> AppResult<Vec<String>> {
        self.db.with_conn(|conn| {
            let mut stmt = conn
                .prepare(
                    "SELECT trial FROM skill_test_runs
                      WHERE company_id = ?1 AND name = ?2 ORDER BY rowid DESC LIMIT 50",
                )
                .map_err(map_sqlite_err)?;
            let rows = stmt
                .query_map(params![company_id, name], |r| r.get(0))
                .map_err(map_sqlite_err)?;
            let mut out = Vec::new();
            for r in rows {
                out.push(r.map_err(map_sqlite_err)?);
            }
            Ok(out)
        })
    }

    /// Inserts a skill test run JSON record.
    pub fn insert_skill_test_run(
        &self,
        company_id: &str,
        name: &str,
        id: &str,
        trial_json: &str,
    ) -> AppResult<()> {
        self.db.with_conn(|conn| {
            conn.execute(
                "INSERT INTO skill_test_runs (company_id, name, id, trial) VALUES (?1, ?2, ?3, ?4)",
                params![company_id, name, id, trial_json],
            )
            .map_err(map_sqlite_err)?;
            Ok(())
        })
    }

    /// Finds a single skill test run JSON record.
    pub fn find_skill_test_run(
        &self,
        company_id: &str,
        name: &str,
        id: &str,
    ) -> AppResult<Option<String>> {
        self.db.with_conn(|conn| {
            conn.query_row(
                "SELECT trial FROM skill_test_runs WHERE company_id = ?1 AND name = ?2 AND id = ?3",
                params![company_id, name, id],
                |r| r.get(0),
            )
            .optional()
            .map_err(map_sqlite_err)
        })
    }

    /// Updates a skill test run JSON record (for pass/fail review notes).
    pub fn update_skill_test_run(
        &self,
        company_id: &str,
        id: &str,
        trial_json: &str,
    ) -> AppResult<()> {
        self.db.with_conn(|conn| {
            conn.execute(
                "UPDATE skill_test_runs SET trial = ?1 WHERE id = ?2 AND company_id = ?3",
                params![trial_json, id, company_id],
            )
            .map_err(map_sqlite_err)?;
            Ok(())
        })
    }
}

/// Persisted `company_skills` table row.
#[derive(Debug, Clone)]
pub struct CompanySkillRow {
    pub name: String,
    pub revision: i64,
    pub published: Option<String>,
    pub archived: bool,
    pub draft: Option<String>,
    pub updated: String,
}

/// Persisted `skill_files` attachment content row.
#[derive(Debug, Clone, serde::Serialize)]
pub struct SkillFileRow {
    pub content: String,
    pub data: String,
    pub mime: String,
}

fn row_to_agent_def(r: &rusqlite::Row<'_>) -> rusqlite::Result<AgentDefRecord> {
    Ok(AgentDefRecord {
        id: r.get(0)?,
        role: r.get(1)?,
        name: r.get(2)?,
        description: r.get(3)?,
        system_prompt: r.get(4)?,
        default_skills_json: r.get(5)?,
        default_tools_json: r.get(6)?,
        is_leader: r.get::<_, i64>(7)? == 1,
        created_at: r.get(8)?,
    })
}

fn row_to_preset(r: &rusqlite::Row<'_>) -> rusqlite::Result<AgentPresetRecord> {
    Ok(AgentPresetRecord {
        id: r.get(0)?,
        company_id: r.get(1)?,
        agent_def_id: r.get(2)?,
        display_name: r.get(3)?,
        enabled: r.get::<_, i64>(4)? == 1,
        model_fk: r.get(5)?,
        tier: r.get(6)?,
        reasoning_effort: r.get(7)?,
        max_tokens: r.get(8)?,
        context_budget_tokens: r.get(9)?,
        system_prompt_override: r.get(10)?,
        require_approval: r.get::<_, i64>(11)? == 1,
    })
}

fn row_to_skill(r: &rusqlite::Row<'_>) -> rusqlite::Result<AgentSkillRecord> {
    Ok(AgentSkillRecord {
        id: r.get(0)?,
        name: r.get(1)?,
        description: r.get(2)?,
        category: r.get(3)?,
        body_md: r.get(4)?,
        origin: r.get(5)?,
        references: None,
    })
}
