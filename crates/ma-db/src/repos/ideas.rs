//! Multi-tenant repository for growth, content, and product/offer ideas (`growth_ideas`).
//!
//! Every query enforces strict `company_id` tenant scoping so ideas from one
//! workspace can never be read, mutated, or enumerated by another workspace.

use rusqlite::{params, types::Value as SqlValue, OptionalExtension};
use serde::{Deserialize, Serialize};

use ma_core::{new_id, now_iso, truncate_str, AppError, AppResult};

use crate::database::{map_sqlite_err, Database};

/// Validated `growth_ideas.category` values.
pub const VALID_IDEA_CATEGORIES: &[&str] = &["content", "product_offer", "growth_channel"];
/// Validated `growth_ideas.status` values.
pub const VALID_IDEA_STATUSES: &[&str] = &["new", "approved", "in_progress", "done", "archived"];
/// Validated `growth_ideas.impact` and `growth_ideas.effort` values.
pub const VALID_IDEA_LEVELS: &[&str] = &["high", "medium", "low"];

const MAX_TITLE_CHARS: usize = 240;
const MAX_SUMMARY_CHARS: usize = 4_000;
const MAX_RATIONALE_CHARS: usize = 4_000;
const MAX_OPTIONAL_TEXT_CHARS: usize = 4_000;
const MAX_EVIDENCE_ITEMS: usize = 20;
const MAX_EVIDENCE_ITEM_CHARS: usize = 300;

/// Persisted growth idea row belonging to a single company workspace.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct GrowthIdeaRecord {
    pub id: String,
    pub company_id: String,
    pub title: String,
    pub category: String,
    pub status: String,
    pub summary: String,
    pub rationale: String,
    pub evidence_sources: Vec<String>,
    pub impact: String,
    pub effort: String,
    pub target_audience: Option<String>,
    pub first_step: Option<String>,
    pub suggested_brief: Option<String>,
    pub generated_by_role: Option<String>,
    pub source_conv_id: Option<String>,
    pub created_by_user_id: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

/// Counts grouped by idea category.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct IdeaCategoryCounts {
    pub content: i64,
    pub product_offer: i64,
    pub growth_channel: i64,
}

/// Counts grouped by idea lifecycle status.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct IdeaStatusCounts {
    pub new: i64,
    pub approved: i64,
    pub in_progress: i64,
    pub done: i64,
    pub archived: i64,
}

/// Aggregate idea counts for the Ideas Hub filter strip.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct IdeaCountsSummary {
    pub total: i64,
    pub by_category: IdeaCategoryCounts,
    pub by_status: IdeaStatusCounts,
}

/// Input payload for creating a new growth idea.
#[derive(Debug, Clone)]
pub struct CreateIdeaInput {
    pub company_id: String,
    pub title: String,
    pub category: String,
    pub status: Option<String>,
    pub summary: String,
    pub rationale: String,
    pub evidence_sources: Vec<String>,
    pub impact: Option<String>,
    pub effort: Option<String>,
    pub target_audience: Option<String>,
    pub first_step: Option<String>,
    pub suggested_brief: Option<String>,
    pub generated_by_role: Option<String>,
    pub source_conv_id: Option<String>,
    pub created_by_user_id: Option<String>,
}

/// Partial update patch for an existing growth idea.
#[derive(Debug, Clone, Default)]
pub struct UpdateIdeaPatch {
    pub title: Option<String>,
    pub category: Option<String>,
    pub status: Option<String>,
    pub summary: Option<String>,
    pub rationale: Option<String>,
    pub evidence_sources: Option<Vec<String>>,
    pub impact: Option<String>,
    pub effort: Option<String>,
    pub target_audience: Option<Option<String>>,
    pub first_step: Option<Option<String>>,
    pub suggested_brief: Option<Option<String>>,
}

/// Filter and pagination options for [`IdeasRepo::list_ideas`].
#[derive(Debug, Clone, Default)]
pub struct ListIdeasFilter {
    pub category: Option<String>,
    pub status: Option<String>,
    pub impact: Option<String>,
    pub query: Option<String>,
    pub limit: i64,
    pub offset: i64,
}

/// Tenant-scoped repository managing `growth_ideas`.
#[derive(Clone)]
pub struct IdeasRepo {
    db: Database,
}

impl IdeasRepo {
    /// Creates a new [`IdeasRepo`] backed by `db`.
    pub fn new(db: Database) -> Self {
        Self { db }
    }

    /// Creates and persists a new growth idea within `input.company_id`.
    pub fn create_idea(&self, input: CreateIdeaInput) -> AppResult<GrowthIdeaRecord> {
        let title = validate_title(&input.title)?;
        let category = validate_category(&input.category)?;
        let status = match input.status.as_deref() {
            Some(s) => validate_status(s)?,
            None => "new",
        };
        let impact = match input.impact.as_deref() {
            Some(v) => validate_level("impact", v)?,
            None => "medium",
        };
        let effort = match input.effort.as_deref() {
            Some(v) => validate_level("effort", v)?,
            None => "medium",
        };
        let summary = truncate_str(input.summary.trim(), MAX_SUMMARY_CHARS);
        let rationale = truncate_str(input.rationale.trim(), MAX_RATIONALE_CHARS);
        let evidence = sanitize_evidence(&input.evidence_sources);
        let evidence_json =
            serde_json::to_string(&evidence).map_err(|e| AppError::internal(e.to_string()))?;
        let target_audience = normalize_optional_text(input.target_audience, 500);
        let first_step = normalize_optional_text(input.first_step, MAX_OPTIONAL_TEXT_CHARS);
        let suggested_brief =
            normalize_optional_text(input.suggested_brief, MAX_OPTIONAL_TEXT_CHARS);
        let generated_by_role = normalize_optional_text(input.generated_by_role, 80);
        let source_conv_id = normalize_optional_text(input.source_conv_id, 80);

        let id = new_id();
        let now = now_iso();

        self.db.with_conn(|conn| {
            // Enforce tenant ownership of optional `source_conv_id` before inserting.
            if let Some(ref conv_id) = source_conv_id {
                let exists: Option<String> = conn
                    .query_row(
                        "SELECT id FROM conversations WHERE company_id = ?1 AND id = ?2",
                        params![input.company_id, conv_id],
                        |r| r.get(0),
                    )
                    .optional()
                    .map_err(map_sqlite_err)?;
                if exists.is_none() {
                    return Err(AppError::not_found("Conversation not found."));
                }
            }

            conn.execute(
                "INSERT INTO growth_ideas (
                   id, company_id, title, category, status, summary, rationale,
                   evidence_sources, impact, effort, target_audience, first_step,
                   suggested_brief, generated_by_role, source_conv_id,
                   created_by_user_id, created_at, updated_at
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18)",
                params![
                    id,
                    input.company_id,
                    title,
                    category,
                    status,
                    summary,
                    rationale,
                    evidence_json,
                    impact,
                    effort,
                    target_audience,
                    first_step,
                    suggested_brief,
                    generated_by_role,
                    source_conv_id,
                    input.created_by_user_id,
                    now,
                    now,
                ],
            )
            .map_err(map_sqlite_err)?;
            Ok(())
        })?;

        self.find_idea(&input.company_id, &id)?
            .ok_or_else(|| AppError::internal("Created growth idea could not be reloaded."))
    }

    /// Finds a single growth idea scoped to `(company_id, id)`.
    pub fn find_idea(&self, company_id: &str, id: &str) -> AppResult<Option<GrowthIdeaRecord>> {
        self.db.with_conn(|conn| {
            conn.query_row(
                "SELECT id, company_id, title, category, status, summary, rationale,
                        evidence_sources, impact, effort, target_audience, first_step,
                        suggested_brief, generated_by_role, source_conv_id,
                        created_by_user_id, created_at, updated_at
                   FROM growth_ideas
                  WHERE company_id = ?1 AND id = ?2",
                params![company_id, id],
                row_to_idea,
            )
            .optional()
            .map_err(map_sqlite_err)
        })
    }

    /// Lists growth ideas for `company_id` matching `filter`, returning `(items, total)`.
    pub fn list_ideas(
        &self,
        company_id: &str,
        filter: &ListIdeasFilter,
    ) -> AppResult<(Vec<GrowthIdeaRecord>, i64)> {
        let mut clauses: Vec<String> = vec!["company_id = ?".to_string()];
        let mut bind: Vec<SqlValue> = vec![SqlValue::Text(company_id.to_string())];

        if let Some(ref cat) = filter.category {
            let trimmed = cat.trim();
            if !trimmed.is_empty() {
                let valid = validate_category(trimmed)?;
                clauses.push("category = ?".to_string());
                bind.push(SqlValue::Text(valid.to_string()));
            }
        }
        if let Some(ref st) = filter.status {
            let trimmed = st.trim();
            if !trimmed.is_empty() {
                let valid = validate_status(trimmed)?;
                clauses.push("status = ?".to_string());
                bind.push(SqlValue::Text(valid.to_string()));
            }
        }
        if let Some(ref imp) = filter.impact {
            let trimmed = imp.trim();
            if !trimmed.is_empty() {
                let valid = validate_level("impact", trimmed)?;
                clauses.push("impact = ?".to_string());
                bind.push(SqlValue::Text(valid.to_string()));
            }
        }
        if let Some(ref q) = filter.query {
            let trimmed = q.trim();
            if !trimmed.is_empty() {
                let pattern = format!("%{}%", escape_like(trimmed));
                clauses.push(
                    "(title LIKE ? ESCAPE '\\' OR summary LIKE ? ESCAPE '\\' \
                      OR rationale LIKE ? ESCAPE '\\' OR COALESCE(target_audience, '') LIKE ? ESCAPE '\\' \
                      OR COALESCE(first_step, '') LIKE ? ESCAPE '\\' OR evidence_sources LIKE ? ESCAPE '\\')"
                        .to_string(),
                );
                for _ in 0..6 {
                    bind.push(SqlValue::Text(pattern.clone()));
                }
            }
        }

        let where_sql = clauses.join(" AND ");
        let limit = if filter.limit <= 0 {
            50
        } else {
            filter.limit.min(200)
        };
        let offset = filter.offset.max(0);

        self.db.with_conn(|conn| {
            let count_sql = format!("SELECT COUNT(*) FROM growth_ideas WHERE {where_sql}");
            let total: i64 = conn
                .query_row(&count_sql, rusqlite::params_from_iter(bind.iter()), |r| {
                    r.get(0)
                })
                .map_err(map_sqlite_err)?;

            let mut list_bind = bind;
            list_bind.push(SqlValue::Integer(limit));
            list_bind.push(SqlValue::Integer(offset));
            let list_sql = format!(
                "SELECT id, company_id, title, category, status, summary, rationale,
                        evidence_sources, impact, effort, target_audience, first_step,
                        suggested_brief, generated_by_role, source_conv_id,
                        created_by_user_id, created_at, updated_at
                   FROM growth_ideas
                  WHERE {where_sql}
                  ORDER BY created_at DESC, rowid DESC
                  LIMIT ? OFFSET ?"
            );
            let mut stmt = conn.prepare(&list_sql).map_err(map_sqlite_err)?;
            let rows = stmt
                .query_map(rusqlite::params_from_iter(list_bind.iter()), row_to_idea)
                .map_err(map_sqlite_err)?;
            let mut items = Vec::new();
            for row in rows {
                items.push(row.map_err(map_sqlite_err)?);
            }
            Ok((items, total))
        })
    }

    /// Applies partial updates to a growth idea owned by `company_id`.
    /// Returns `Ok(None)` when the idea does not exist in `company_id`.
    pub fn update_idea(
        &self,
        company_id: &str,
        id: &str,
        patch: UpdateIdeaPatch,
    ) -> AppResult<Option<GrowthIdeaRecord>> {
        self.db.with_conn(|conn| {
            let Some(current) = conn
                .query_row(
                    "SELECT id, company_id, title, category, status, summary, rationale,
                            evidence_sources, impact, effort, target_audience, first_step,
                            suggested_brief, generated_by_role, source_conv_id,
                            created_by_user_id, created_at, updated_at
                       FROM growth_ideas
                      WHERE company_id = ?1 AND id = ?2",
                    params![company_id, id],
                    row_to_idea,
                )
                .optional()
                .map_err(map_sqlite_err)?
            else {
                return Ok(None);
            };

            let title = match patch.title {
                Some(ref t) => validate_title(t)?,
                None => current.title,
            };
            let category = match patch.category {
                Some(ref c) => validate_category(c)?.to_string(),
                None => current.category,
            };
            let status = match patch.status {
                Some(ref s) => validate_status(s)?.to_string(),
                None => current.status,
            };
            let summary = match patch.summary {
                Some(ref s) => truncate_str(s.trim(), MAX_SUMMARY_CHARS),
                None => current.summary,
            };
            let rationale = match patch.rationale {
                Some(ref r) => truncate_str(r.trim(), MAX_RATIONALE_CHARS),
                None => current.rationale,
            };
            let evidence_sources = match patch.evidence_sources {
                Some(ref list) => sanitize_evidence(list),
                None => current.evidence_sources,
            };
            let evidence_json = serde_json::to_string(&evidence_sources)
                .map_err(|e| AppError::internal(e.to_string()))?;
            let impact = match patch.impact {
                Some(ref v) => validate_level("impact", v)?.to_string(),
                None => current.impact,
            };
            let effort = match patch.effort {
                Some(ref v) => validate_level("effort", v)?.to_string(),
                None => current.effort,
            };
            let target_audience = match patch.target_audience {
                Some(opt) => normalize_optional_text(opt, 500),
                None => current.target_audience,
            };
            let first_step = match patch.first_step {
                Some(opt) => normalize_optional_text(opt, MAX_OPTIONAL_TEXT_CHARS),
                None => current.first_step,
            };
            let suggested_brief = match patch.suggested_brief {
                Some(opt) => normalize_optional_text(opt, MAX_OPTIONAL_TEXT_CHARS),
                None => current.suggested_brief,
            };
            let updated_at = now_iso();

            conn.execute(
                "UPDATE growth_ideas
                    SET title = ?1, category = ?2, status = ?3, summary = ?4, rationale = ?5,
                        evidence_sources = ?6, impact = ?7, effort = ?8, target_audience = ?9,
                        first_step = ?10, suggested_brief = ?11, updated_at = ?12
                  WHERE company_id = ?13 AND id = ?14",
                params![
                    title,
                    category,
                    status,
                    summary,
                    rationale,
                    evidence_json,
                    impact,
                    effort,
                    target_audience,
                    first_step,
                    suggested_brief,
                    updated_at,
                    company_id,
                    id,
                ],
            )
            .map_err(map_sqlite_err)?;

            conn.query_row(
                "SELECT id, company_id, title, category, status, summary, rationale,
                        evidence_sources, impact, effort, target_audience, first_step,
                        suggested_brief, generated_by_role, source_conv_id,
                        created_by_user_id, created_at, updated_at
                   FROM growth_ideas
                  WHERE company_id = ?1 AND id = ?2",
                params![company_id, id],
                row_to_idea,
            )
            .optional()
            .map_err(map_sqlite_err)
        })
    }

    /// Deletes a growth idea owned by `company_id`. Returns `true` if a row was deleted.
    pub fn delete_idea(&self, company_id: &str, id: &str) -> AppResult<bool> {
        self.db.with_conn(|conn| {
            let rows = conn
                .execute(
                    "DELETE FROM growth_ideas WHERE company_id = ?1 AND id = ?2",
                    params![company_id, id],
                )
                .map_err(map_sqlite_err)?;
            Ok(rows > 0)
        })
    }

    /// Computes aggregate idea counts by category and status for `company_id`.
    pub fn counts_summary(&self, company_id: &str) -> AppResult<IdeaCountsSummary> {
        self.db.with_conn(|conn| {
            conn.query_row(
                "SELECT COUNT(*),
                        COALESCE(SUM(CASE WHEN category = 'content' THEN 1 ELSE 0 END), 0),
                        COALESCE(SUM(CASE WHEN category = 'product_offer' THEN 1 ELSE 0 END), 0),
                        COALESCE(SUM(CASE WHEN category = 'growth_channel' THEN 1 ELSE 0 END), 0),
                        COALESCE(SUM(CASE WHEN status = 'new' THEN 1 ELSE 0 END), 0),
                        COALESCE(SUM(CASE WHEN status = 'approved' THEN 1 ELSE 0 END), 0),
                        COALESCE(SUM(CASE WHEN status = 'in_progress' THEN 1 ELSE 0 END), 0),
                        COALESCE(SUM(CASE WHEN status = 'done' THEN 1 ELSE 0 END), 0),
                        COALESCE(SUM(CASE WHEN status = 'archived' THEN 1 ELSE 0 END), 0)
                   FROM growth_ideas
                  WHERE company_id = ?1",
                [company_id],
                |r| {
                    Ok(IdeaCountsSummary {
                        total: r.get(0)?,
                        by_category: IdeaCategoryCounts {
                            content: r.get(1)?,
                            product_offer: r.get(2)?,
                            growth_channel: r.get(3)?,
                        },
                        by_status: IdeaStatusCounts {
                            new: r.get(4)?,
                            approved: r.get(5)?,
                            in_progress: r.get(6)?,
                            done: r.get(7)?,
                            archived: r.get(8)?,
                        },
                    })
                },
            )
            .map_err(map_sqlite_err)
        })
    }
}

fn validate_title(raw: &str) -> AppResult<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(AppError::validation("Idea title cannot be empty."));
    }
    if trimmed.chars().count() > MAX_TITLE_CHARS {
        return Err(AppError::validation(format!(
            "Idea title cannot exceed {MAX_TITLE_CHARS} characters."
        )));
    }
    Ok(trimmed.to_string())
}

fn validate_category(raw: &str) -> AppResult<&'static str> {
    VALID_IDEA_CATEGORIES
        .iter()
        .copied()
        .find(|v| *v == raw)
        .ok_or_else(|| {
            AppError::validation(format!(
                "Invalid idea category '{raw}'. Expected one of: {}.",
                VALID_IDEA_CATEGORIES.join(", ")
            ))
        })
}

fn validate_status(raw: &str) -> AppResult<&'static str> {
    VALID_IDEA_STATUSES
        .iter()
        .copied()
        .find(|v| *v == raw)
        .ok_or_else(|| {
            AppError::validation(format!(
                "Invalid idea status '{raw}'. Expected one of: {}.",
                VALID_IDEA_STATUSES.join(", ")
            ))
        })
}

fn validate_level(field: &str, raw: &str) -> AppResult<&'static str> {
    VALID_IDEA_LEVELS
        .iter()
        .copied()
        .find(|v| *v == raw)
        .ok_or_else(|| {
            AppError::validation(format!(
                "Invalid idea {field} '{raw}'. Expected one of: {}.",
                VALID_IDEA_LEVELS.join(", ")
            ))
        })
}

fn normalize_optional_text(value: Option<String>, max_chars: usize) -> Option<String> {
    value
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .map(|s| truncate_str(&s, max_chars))
}

fn sanitize_evidence(items: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    for raw in items {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        let clean = truncate_str(trimmed, MAX_EVIDENCE_ITEM_CHARS);
        if !out.contains(&clean) {
            out.push(clean);
            if out.len() >= MAX_EVIDENCE_ITEMS {
                break;
            }
        }
    }
    out
}

fn escape_like(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '\\' | '%' | '_' => {
                out.push('\\');
                out.push(ch);
            }
            other => out.push(other),
        }
    }
    out
}

fn row_to_idea(row: &rusqlite::Row<'_>) -> rusqlite::Result<GrowthIdeaRecord> {
    let evidence_raw: String = row.get(7)?;
    let evidence_sources: Vec<String> = serde_json::from_str(&evidence_raw).unwrap_or_default();
    Ok(GrowthIdeaRecord {
        id: row.get(0)?,
        company_id: row.get(1)?,
        title: row.get(2)?,
        category: row.get(3)?,
        status: row.get(4)?,
        summary: row.get(5)?,
        rationale: row.get(6)?,
        evidence_sources,
        impact: row.get(8)?,
        effort: row.get(9)?,
        target_audience: row.get(10)?,
        first_step: row.get(11)?,
        suggested_brief: row.get(12)?,
        generated_by_role: row.get(13)?,
        source_conv_id: row.get(14)?,
        created_by_user_id: row.get(15)?,
        created_at: row.get(16)?,
        updated_at: row.get(17)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::repos::auth::CreateUserInput;
    use crate::Repos;

    fn setup() -> (Repos, String, String, String) {
        let repos = Repos::open(":memory:", "test-secret-key-at-least-16-chars").unwrap();
        let u_a = repos
            .auth
            .create_user(CreateUserInput {
                email: "a@ideas.test".into(),
                password: "password-long-123".into(),
                name: "User A".into(),
                is_admin: false,
                approval_status: "approved".into(),
                account_type: "user".into(),
                must_change_password: false,
            })
            .unwrap();
        let co_a = repos.auth.create_company("Alpha Co", &u_a.id).unwrap();
        let co_b = repos.auth.create_company("Beta Co", &u_a.id).unwrap();
        (repos, co_a.id, co_b.id, u_a.id)
    }

    #[test]
    fn ideas_crud_filters_counts_and_tenant_isolation() {
        let (repos, co_a, co_b, user_id) = setup();
        let conv_b = repos
            .work
            .create_conversation(&co_b, &user_id, "Beta Conv", "vi")
            .unwrap();

        // Cross-tenant source_conv_id must be rejected.
        let cross_err = repos.ideas.create_idea(CreateIdeaInput {
            company_id: co_a.clone(),
            title: "Cross-tenant link".into(),
            category: "content".into(),
            status: None,
            summary: String::new(),
            rationale: String::new(),
            evidence_sources: vec![],
            impact: None,
            effort: None,
            target_audience: None,
            first_step: None,
            suggested_brief: None,
            generated_by_role: None,
            source_conv_id: Some(conv_b.id.clone()),
            created_by_user_id: Some(user_id.clone()),
        });
        assert!(cross_err.is_err());

        // Validation rejects empty title or invalid enum values.
        assert!(repos
            .ideas
            .create_idea(CreateIdeaInput {
                company_id: co_a.clone(),
                title: "   ".into(),
                category: "content".into(),
                status: None,
                summary: String::new(),
                rationale: String::new(),
                evidence_sources: vec![],
                impact: None,
                effort: None,
                target_audience: None,
                first_step: None,
                suggested_brief: None,
                generated_by_role: None,
                source_conv_id: None,
                created_by_user_id: None,
            })
            .is_err());
        assert!(repos
            .ideas
            .create_idea(CreateIdeaInput {
                company_id: co_a.clone(),
                title: "Invalid cat".into(),
                category: "bogus".into(),
                status: None,
                summary: String::new(),
                rationale: String::new(),
                evidence_sources: vec![],
                impact: None,
                effort: None,
                target_audience: None,
                first_step: None,
                suggested_brief: None,
                generated_by_role: None,
                source_conv_id: None,
                created_by_user_id: None,
            })
            .is_err());

        // Create 3 ideas across categories in co_a + 1 in co_b.
        let i1 = repos
            .ideas
            .create_idea(CreateIdeaInput {
                company_id: co_a.clone(),
                title: "SEO pillar guide 100%".into(),
                category: "content".into(),
                status: None,
                summary: "Write deep comparison guide".into(),
                rationale: "GSC shows high impressions on query".into(),
                evidence_sources: vec!["GSC: query X".into(), "  ".into(), "GSC: query X".into()],
                impact: Some("high".into()),
                effort: Some("low".into()),
                target_audience: Some("SME owners".into()),
                first_step: Some("Draft outline".into()),
                suggested_brief: Some("Mục tiêu: tăng 20% traffic".into()),
                generated_by_role: Some("market-research".into()),
                source_conv_id: None,
                created_by_user_id: Some(user_id.clone()),
            })
            .unwrap();
        assert_eq!(i1.status, "new");
        assert_eq!(i1.evidence_sources, vec!["GSC: query X".to_string()]);

        let i2 = repos
            .ideas
            .create_idea(CreateIdeaInput {
                company_id: co_a.clone(),
                title: "Annual maintenance bundle".into(),
                category: "product_offer".into(),
                status: Some("approved".into()),
                summary: "Add yearly support add-on".into(),
                rationale: "3 customer emails asked for annual care".into(),
                evidence_sources: vec!["Email: support inquiry".into()],
                impact: Some("high".into()),
                effort: Some("medium".into()),
                target_audience: None,
                first_step: None,
                suggested_brief: None,
                generated_by_role: Some("marketing-leader".into()),
                source_conv_id: None,
                created_by_user_id: Some(user_id.clone()),
            })
            .unwrap();

        let _i3 = repos
            .ideas
            .create_idea(CreateIdeaInput {
                company_id: co_a.clone(),
                title: "Partner referral pilot".into(),
                category: "growth_channel".into(),
                status: Some("in_progress".into()),
                summary: "Co-market with accounting agencies".into(),
                rationale: "Shared ICP".into(),
                evidence_sources: vec![],
                impact: Some("medium".into()),
                effort: Some("high".into()),
                target_audience: None,
                first_step: None,
                suggested_brief: None,
                generated_by_role: None,
                source_conv_id: None,
                created_by_user_id: Some(user_id.clone()),
            })
            .unwrap();

        let _b1 = repos
            .ideas
            .create_idea(CreateIdeaInput {
                company_id: co_b.clone(),
                title: "Beta secret idea".into(),
                category: "content".into(),
                status: None,
                summary: "Only visible to Beta".into(),
                rationale: String::new(),
                evidence_sources: vec![],
                impact: Some("low".into()),
                effort: Some("low".into()),
                target_audience: None,
                first_step: None,
                suggested_brief: None,
                generated_by_role: None,
                source_conv_id: Some(conv_b.id),
                created_by_user_id: Some(user_id),
            })
            .unwrap();

        // Counts summary is strictly scoped to co_a.
        let counts = repos.ideas.counts_summary(&co_a).unwrap();
        assert_eq!(counts.total, 3);
        assert_eq!(counts.by_category.content, 1);
        assert_eq!(counts.by_category.product_offer, 1);
        assert_eq!(counts.by_category.growth_channel, 1);
        assert_eq!(counts.by_status.new, 1);
        assert_eq!(counts.by_status.approved, 1);
        assert_eq!(counts.by_status.in_progress, 1);

        // Filter by category + impact + escaped LIKE wildcard `%`.
        let (filtered, total) = repos
            .ideas
            .list_ideas(
                &co_a,
                &ListIdeasFilter {
                    category: Some("content".into()),
                    impact: Some("high".into()),
                    query: Some("100%".into()),
                    limit: 20,
                    offset: 0,
                    ..Default::default()
                },
            )
            .unwrap();
        assert_eq!(total, 1);
        assert_eq!(filtered[0].id, i1.id);

        // Partial update preserves unspecified optional fields and can explicitly clear one.
        let updated = repos
            .ideas
            .update_idea(
                &co_a,
                &i1.id,
                UpdateIdeaPatch {
                    status: Some("approved".into()),
                    target_audience: Some(None),
                    ..Default::default()
                },
            )
            .unwrap()
            .unwrap();
        assert_eq!(updated.status, "approved");
        assert_eq!(updated.target_audience, None);
        assert_eq!(updated.first_step.as_deref(), Some("Draft outline"));

        // Tenant isolation: co_b cannot read, update, or delete co_a's idea.
        assert!(repos.ideas.find_idea(&co_b, &i2.id).unwrap().is_none());
        assert!(repos
            .ideas
            .update_idea(
                &co_b,
                &i2.id,
                UpdateIdeaPatch {
                    status: Some("done".into()),
                    ..Default::default()
                }
            )
            .unwrap()
            .is_none());
        assert!(!repos.ideas.delete_idea(&co_b, &i2.id).unwrap());

        // Delete works within owning company.
        assert!(repos.ideas.delete_idea(&co_a, &i2.id).unwrap());
        assert!(repos.ideas.find_idea(&co_a, &i2.id).unwrap().is_none());
    }

    #[test]
    fn same_millisecond_messages_and_ideas_preserve_insertion_order() {
        use crate::repos::work::AddMessageInput;

        let (repos, co_a, _co_b, user_id) = setup();
        let conv = repos
            .work
            .create_conversation(&co_a, &user_id, "Ordering Test", "vi")
            .unwrap();

        // Rapidly insert 20 user/assistant pairs inside the same millisecond(s).
        for idx in 0..20 {
            repos
                .work
                .add_message(AddMessageInput {
                    conversation_id: conv.id.clone(),
                    company_id: co_a.clone(),
                    role: "user".into(),
                    author_kind: "user".into(),
                    author_agent: None,
                    content_md: format!("user-{idx}"),
                    meta: None,
                    tokens_in: 0,
                    tokens_out: 0,
                    cost_usd: 0.0,
                })
                .unwrap();
            repos
                .work
                .add_message(AddMessageInput {
                    conversation_id: conv.id.clone(),
                    company_id: co_a.clone(),
                    role: "assistant".into(),
                    author_kind: "leader".into(),
                    author_agent: Some("marketing-leader".into()),
                    content_md: format!("assistant-{idx}"),
                    meta: None,
                    tokens_in: 0,
                    tokens_out: 0,
                    cost_usd: 0.0,
                })
                .unwrap();
        }
        let msgs = repos.work.list_messages(&co_a, &conv.id).unwrap();
        assert_eq!(msgs.len(), 40);
        for idx in 0..20 {
            assert_eq!(msgs[idx * 2].content_md, format!("user-{idx}"));
            assert_eq!(msgs[idx * 2 + 1].content_md, format!("assistant-{idx}"));
        }

        // Rapidly insert 12 ideas and verify newest-first deterministic ordering.
        for idx in 0..12 {
            repos
                .ideas
                .create_idea(CreateIdeaInput {
                    company_id: co_a.clone(),
                    title: format!("Idea #{idx}"),
                    category: "content".into(),
                    status: None,
                    summary: String::new(),
                    rationale: String::new(),
                    evidence_sources: vec![],
                    impact: None,
                    effort: None,
                    target_audience: None,
                    first_step: None,
                    suggested_brief: None,
                    generated_by_role: None,
                    source_conv_id: None,
                    created_by_user_id: Some(user_id.clone()),
                })
                .unwrap();
        }
        let (items, total) = repos
            .ideas
            .list_ideas(
                &co_a,
                &ListIdeasFilter {
                    limit: 20,
                    offset: 0,
                    ..Default::default()
                },
            )
            .unwrap();
        assert_eq!(total, 12);
        for (idx, item) in items.iter().enumerate() {
            assert_eq!(item.title, format!("Idea #{}", 11 - idx));
        }
    }
}
