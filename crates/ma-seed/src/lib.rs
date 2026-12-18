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

/// Installs or repairs the global catalog (11 built-in agents + 40 built-in/SEO skills).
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
        assert_eq!(cat.skills, 40);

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

    #[test]
    fn wordpress_and_gsc_grants_are_seeded_and_synced_across_roles() {
        let find_seed = |role: &str| {
            AGENT_DEF_SEEDS
                .iter()
                .find(|def| def.role == role)
                .unwrap_or_else(|| panic!("missing seed for {role}"))
        };

        let leader_seed = find_seed("marketing-leader");
        assert_eq!(
            leader_seed.default_tools,
            &[
                "kb_search",
                "kb_read",
                "content_tracker_read",
                "content_tracker_propose_edit",
                "gsc_query",
                "gsc_opportunities",
                "wordpress_sites",
                "wordpress_read",
                "wordpress_audit",
                "email_inbox_list",
                "email_inbox_read",
                "artifact_publish",
                "agent_ask",
                "blocker_report",
            ]
        );

        let seo_seed = find_seed("seo-technical");
        assert_eq!(
            seo_seed.default_tools,
            &[
                "kb_search",
                "kb_read",
                "kb_write",
                "content_tracker_read",
                "content_tracker_propose_edit",
                "gsc_query",
                "gsc_inspect_url",
                "gsc_opportunities",
                "web_search",
                "http_fetch",
                "wordpress_sites",
                "wordpress_read",
                "wordpress_audit",
                "artifact_publish",
                "agent_ask",
                "agent_escalate",
            ]
        );

        let web_seed = find_seed("web-technical");
        assert_eq!(
            web_seed.default_tools,
            &[
                "kb_search",
                "kb_read",
                "kb_write",
                "content_tracker_read",
                "gsc_query",
                "gsc_opportunities",
                "files_read",
                "files_write",
                "artifact_publish",
                "http_fetch",
                "web_search",
                "web_scrape",
                "wordpress_sites",
                "wordpress_read",
                "wordpress_content",
                "wordpress_seo",
                "wordpress_admin",
                "wordpress_audit",
                "wordpress_optimize",
                "wordpress_restore",
                "agent_ask",
                "agent_escalate",
            ]
        );

        let repos = Repos::open(":memory:", "test-secret-key-at-least-16-chars").expect("open db");
        seed_catalog(&repos).expect("seed catalog");
        let seeded = seed_company(
            &repos,
            SeedCompanyOptions {
                company_name: "Grant Sync Co".to_string(),
                owner_email: Some("grants@demo.vn".to_string()),
                owner_password: Some("super-secret-pass".to_string()),
                owner_name: Some("Grants Owner".to_string()),
                with_demo_knowledge: false,
                kb_root: None,
            },
        )
        .expect("seed company");

        // Freshly seeded company resolves all expected grants on all three roles.
        for (role, expected_tools) in [
            ("marketing-leader", leader_seed.default_tools),
            ("seo-technical", seo_seed.default_tools),
            ("web-technical", web_seed.default_tools),
        ] {
            let resolved = repos
                .team
                .resolve_agent(&seeded.company.id, role)
                .expect("resolve agent");
            for tool in expected_tools {
                assert!(
                    resolved.tool_names.iter().any(|t| t == tool),
                    "{role} should be granted {tool}"
                );
            }
            if role != "web-technical" {
                for mutating in [
                    "wordpress_content",
                    "wordpress_seo",
                    "wordpress_admin",
                    "wordpress_optimize",
                    "wordpress_restore",
                ] {
                    assert!(
                        !resolved.tool_names.iter().any(|t| t == mutating),
                        "{role} must not be granted mutating tool {mutating}"
                    );
                }
            }
        }

        // Simulate an existing company created before the new grants (preserving a custom tool).
        for (role, old_subset) in [
            (
                "marketing-leader",
                vec!["kb_read".to_string(), "custom_leader_tool".to_string()],
            ),
            (
                "seo-technical",
                vec!["kb_read".to_string(), "custom_seo_tool".to_string()],
            ),
            (
                "web-technical",
                vec!["wordpress_read".to_string(), "custom_web_tool".to_string()],
            ),
        ] {
            let def = repos.team.find_agent_def_by_role(role).unwrap().unwrap();
            let preset = repos
                .team
                .find_preset(&seeded.company.id, &def.id)
                .unwrap()
                .unwrap();
            repos
                .team
                .set_preset_tools(&preset.id, &seeded.company.id, &old_subset)
                .unwrap();
        }

        let synced = sync_all_companies_defaults(&repos).expect("sync_all_companies_defaults");
        assert_eq!(synced.len(), 1);
        assert!(synced[0].tools_added > 0);

        let leader = repos
            .team
            .resolve_agent(&seeded.company.id, "marketing-leader")
            .unwrap();
        assert!(leader
            .tool_names
            .contains(&"custom_leader_tool".to_string()));
        for tool in ["wordpress_sites", "wordpress_read", "wordpress_audit"] {
            assert!(leader.tool_names.contains(&tool.to_string()));
        }

        let seo = repos
            .team
            .resolve_agent(&seeded.company.id, "seo-technical")
            .unwrap();
        assert!(seo.tool_names.contains(&"custom_seo_tool".to_string()));
        for tool in ["wordpress_sites", "wordpress_read", "wordpress_audit"] {
            assert!(seo.tool_names.contains(&tool.to_string()));
        }

        let web = repos
            .team
            .resolve_agent(&seeded.company.id, "web-technical")
            .unwrap();
        assert!(web.tool_names.contains(&"custom_web_tool".to_string()));
        for tool in [
            "gsc_query",
            "gsc_opportunities",
            "wordpress_sites",
            "wordpress_read",
            "wordpress_content",
            "wordpress_seo",
            "wordpress_admin",
            "wordpress_audit",
            "wordpress_optimize",
            "wordpress_restore",
        ] {
            assert!(web.tool_names.contains(&tool.to_string()));
        }
    }

    #[test]
    fn growth_ideation_skill_and_market_research_grants_are_seeded_and_synced() {
        let repos = Repos::open(":memory:", "test-secret-key-at-least-16-chars").expect("open db");
        let cat = seed_catalog(&repos).expect("seed catalog");
        assert_eq!(cat.skills, 40);

        let skill = repos
            .team
            .find_skill_by_name("growth-ideation")
            .unwrap()
            .expect("growth-ideation skill should exist");
        assert_eq!(skill.category, "research");
        assert!(skill.body_md.contains("content"));
        assert!(skill.body_md.contains("product_offer"));
        assert!(skill.body_md.contains("growth_channel"));

        let seeded = seed_company(
            &repos,
            SeedCompanyOptions {
                company_name: "Ideation Co".to_string(),
                owner_email: Some("ideas@demo.vn".to_string()),
                owner_password: Some("super-secret-pass".to_string()),
                owner_name: Some("Ideas Owner".to_string()),
                with_demo_knowledge: false,
                kb_root: None,
            },
        )
        .expect("seed company");

        let leader = repos
            .team
            .resolve_agent(&seeded.company.id, "marketing-leader")
            .expect("resolve leader");
        assert!(leader.skills.iter().any(|s| s.name == "growth-ideation"));

        let mr = repos
            .team
            .resolve_agent(&seeded.company.id, "market-research")
            .expect("resolve market-research");
        assert!(mr.skills.iter().any(|s| s.name == "growth-ideation"));
        for tool in [
            "gsc_query",
            "gsc_opportunities",
            "email_inbox_list",
            "email_inbox_read",
        ] {
            assert!(
                mr.tool_names.iter().any(|t| t == tool),
                "market-research must be granted {tool}"
            );
        }
        assert!(
            mr.knowledge_read.iter().any(|c| c == "40-du-lieu"),
            "market-research must be able to read 40-du-lieu"
        );

        // Simulate an older preset missing newly added defaults while carrying custom entries.
        let mr_def = repos
            .team
            .find_agent_def_by_role("market-research")
            .unwrap()
            .unwrap();
        let mr_preset = repos
            .team
            .find_preset(&seeded.company.id, &mr_def.id)
            .unwrap()
            .unwrap();
        repos
            .team
            .set_preset_skills(
                &mr_preset.id,
                &seeded.company.id,
                &["market-research".into(), "custom-mr-skill".into()],
            )
            .unwrap();
        repos
            .team
            .set_preset_tools(
                &mr_preset.id,
                &seeded.company.id,
                &["kb_search".into(), "custom_mr_tool".into()],
            )
            .unwrap();

        let synced = sync_all_companies_defaults(&repos).expect("sync defaults");
        assert_eq!(synced.len(), 1);
        assert!(synced[0].skills_added >= 1);
        assert!(synced[0].tools_added >= 4);

        let mr_after = repos
            .team
            .resolve_agent(&seeded.company.id, "market-research")
            .unwrap();
        assert!(mr_after.skills.iter().any(|s| s.name == "growth-ideation"));
        assert!(mr_after.tool_names.contains(&"custom_mr_tool".to_string()));
        for tool in [
            "gsc_query",
            "gsc_opportunities",
            "email_inbox_list",
            "email_inbox_read",
        ] {
            assert!(mr_after.tool_names.contains(&tool.to_string()));
        }
    }

    #[test]
    fn pre_0038_database_upgrades_kb_acl_and_syncs_defaults_without_overwriting_overrides() {
        let tmp = std::env::temp_dir().join(format!("ma-upgrade-0038-{}.db", ma_core::new_id()));
        let db_path = tmp.to_string_lossy().into_owned();
        let secret = "test-secret-key-at-least-16-chars";

        let (co1_id, co2_id, mr_def_id) = {
            let repos = Repos::open(&db_path, secret).expect("open initial db");
            seed_catalog(&repos).expect("seed catalog");
            let s1 = seed_company(
                &repos,
                SeedCompanyOptions {
                    company_name: "Legacy One".into(),
                    owner_email: Some("one@legacy.vn".into()),
                    owner_password: Some("super-secret-pass".into()),
                    owner_name: Some("One".into()),
                    with_demo_knowledge: false,
                    kb_root: None,
                },
            )
            .expect("seed co1");
            let s2 = seed_company(
                &repos,
                SeedCompanyOptions {
                    company_name: "Legacy Two".into(),
                    owner_email: Some("two@legacy.vn".into()),
                    owner_password: Some("super-secret-pass".into()),
                    owner_name: Some("Two".into()),
                    with_demo_knowledge: false,
                    kb_root: None,
                },
            )
            .expect("seed co2");

            let mr_def = repos
                .team
                .find_agent_def_by_role("market-research")
                .unwrap()
                .unwrap();
            let mr_preset1 = repos
                .team
                .find_preset(&s1.company.id, &mr_def.id)
                .unwrap()
                .unwrap();
            repos
                .team
                .update_preset(
                    &s1.company.id,
                    &mr_def.id,
                    ma_db::repos::team::UpdatePresetPatch {
                        system_prompt_override: Some(Some("Custom MR Prompt".into())),
                        ..Default::default()
                    },
                )
                .unwrap();
            repos
                .team
                .set_preset_skills(&mr_preset1.id, &s1.company.id, &["market-research".into()])
                .unwrap();
            repos
                .team
                .set_preset_tools(&mr_preset1.id, &s1.company.id, &["kb_search".into()])
                .unwrap();

            // Roll back DB state to simulate pre-0038 production SQLite:
            // co1 has `40-du-lieu` row with `can_read = 0`; co2 is missing the `40-du-lieu` row completely.
            repos
                .db
                .with_conn(|conn| {
                    conn.execute(
                        "UPDATE kb_acl SET can_read = 0 WHERE company_id = ?1 AND category = '40-du-lieu' AND agent_def_id = ?2",
                        [&s1.company.id, &mr_def.id],
                    )
                    .unwrap();
                    conn.execute(
                        "DELETE FROM kb_acl WHERE company_id = ?1 AND category = '40-du-lieu' AND agent_def_id = ?2",
                        [&s2.company.id, &mr_def.id],
                    )
                    .unwrap();
                    conn.execute("DROP TABLE growth_ideas", []).unwrap();
                    conn.execute(
                        "DELETE FROM schema_migrations WHERE id = '0038_growth_ideas'",
                        [],
                    )
                    .unwrap();
                    Ok(())
                })
                .unwrap();
            (s1.company.id, s2.company.id, mr_def.id)
        };

        // Re-open DB (applies 0038_growth_ideas) + startup catalog & company sync.
        {
            let repos = Repos::open(&db_path, secret).expect("reopen upgraded db");
            seed_catalog(&repos).expect("reseed catalog");
            sync_all_companies_defaults(&repos).expect("sync defaults");

            let mr1 = repos
                .team
                .resolve_agent(&co1_id, "market-research")
                .expect("resolve co1 market-research");
            assert!(mr1.knowledge_read.iter().any(|c| c == "40-du-lieu"));
            assert!(mr1.skills.iter().any(|s| s.name == "growth-ideation"));
            assert!(mr1.tool_names.contains(&"gsc_opportunities".to_string()));
            assert!(mr1.tool_names.contains(&"email_inbox_list".to_string()));
            assert_eq!(
                mr1.preset.system_prompt_override.as_deref(),
                Some("Custom MR Prompt")
            );

            let mr2 = repos
                .team
                .resolve_agent(&co2_id, "market-research")
                .expect("resolve co2 market-research");
            assert!(
                mr2.knowledge_read.iter().any(|c| c == "40-du-lieu"),
                "missing 40-du-lieu ACL row must also be upgraded on 0038"
            );

            // Admin later revokes `40-du-lieu` on co1 -> next server restart must NOT revert it.
            let mut acl: Vec<(String, bool, bool)> = repos
                .team
                .list_knowledge_acl(&co1_id, &mr_def_id)
                .unwrap()
                .into_iter()
                .map(|r| {
                    let read = if r.category == "40-du-lieu" {
                        false
                    } else {
                        r.can_read
                    };
                    (r.category, read, r.can_write)
                })
                .collect();
            acl.sort_by(|a, b| a.0.cmp(&b.0));
            repos
                .team
                .set_knowledge_acl(&co1_id, &mr_def_id, &acl)
                .unwrap();
        }

        // Second restart verifies admin revocation of `40-du-lieu` is respected.
        {
            let repos = Repos::open(&db_path, secret).expect("reopen second restart");
            seed_catalog(&repos).expect("reseed catalog");
            sync_all_companies_defaults(&repos).expect("sync defaults");
            let mr1 = repos
                .team
                .resolve_agent(&co1_id, "market-research")
                .expect("resolve co1 market-research");
            assert!(
                !mr1.knowledge_read.iter().any(|c| c == "40-du-lieu"),
                "admin ACL customization must persist across restarts"
            );
        }

        let _ = std::fs::remove_file(&tmp);
    }
}
