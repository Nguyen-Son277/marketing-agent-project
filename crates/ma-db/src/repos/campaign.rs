//! CampaignLoop agencies, automation policies, campaigns, audiences, consent ledger,
//! execution job leases, and metric snapshots repository.

use chrono::{Duration, SecondsFormat, Utc};
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use ma_core::{new_id, now_iso, prefixed_id, slugify, AppError, AppResult};

use crate::database::{map_sqlite_err, Database};

/// Agency record joined with caller's agency role.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgencyView {
    pub id: String,
    pub name: String,
    pub slug: String,
    pub role: String,
    pub created_at: String,
}

/// Client company linked to an agency with campaign activity summary.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgencyClientView {
    pub id: String,
    pub name: String,
    pub slug: String,
    pub role: Option<String>,
    pub campaign_count: i64,
    pub active_campaigns: i64,
    pub queued_jobs: i64,
}

/// Company automation safety policy controlling CampaignLoop dispatch.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AutomationPolicyView {
    pub company_id: String,
    pub enabled: bool,
    pub timezone: String,
    pub channels: Vec<String>,
    pub max_posts_per_day: i64,
    pub max_emails_per_day: i64,
    pub allowed_hosts: Vec<String>,
    pub quiet_start: Option<String>,
    pub quiet_end: Option<String>,
    pub kill_switch: bool,
    pub version: i64,
    pub updated_at: String,
}

/// Scheduled channel deliverable item inside a campaign.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CampaignItemView {
    pub id: String,
    pub channel: String,
    pub title: String,
    pub content: String,
    pub link: Option<String>,
    pub audience_id: Option<String>,
    pub scheduled_at: Option<String>,
    pub status: String,
    pub provider_ref: Option<String>,
    pub idempotency_key: String,
    pub created_at: String,
    pub updated_at: String,
}

/// Campaign record with nested channel items.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CampaignView {
    pub id: String,
    pub company_id: String,
    pub name: String,
    pub status: String,
    pub timezone: String,
    pub objective: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    pub items: Vec<CampaignItemView>,
}

/// Audience summary with consent breakdown.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AudienceView {
    pub id: String,
    pub name: String,
    pub contact_count: i64,
    pub opted_in_count: i64,
    pub unsubscribed_count: i64,
    pub created_at: String,
}

/// Individual audience contact row.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AudienceContactView {
    pub id: String,
    pub audience_id: String,
    pub email: String,
    pub name: Option<String>,
    pub consent_status: String,
    pub source: Option<String>,
    pub consent_at: Option<String>,
    pub unsubscribed_at: Option<String>,
}

/// Execution job queued or dispatched by the CampaignLoop worker.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExecutionJobView {
    pub id: String,
    pub company_id: String,
    pub campaign_item_id: String,
    pub contact_id: Option<String>,
    pub status: String,
    pub run_at: String,
    pub attempts: i64,
    pub provider_request_id: Option<String>,
    pub error: Option<String>,
    pub updated_at: String,
}

/// Execution attempt audit row.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExecutionAttemptView {
    pub id: String,
    pub job_id: String,
    pub attempt: i64,
    pub status: String,
    pub provider_request_id: Option<String>,
    pub error: Option<String>,
    pub started_at: String,
    pub finished_at: Option<String>,
}

/// Channel metric snapshot row.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MetricSnapshotView {
    pub id: String,
    pub campaign_item_id: String,
    pub channel: String,
    pub metric_date: String,
    pub metrics: Value,
    pub created_at: String,
}

/// Input for creating an item inside a campaign.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateCampaignItemInput {
    pub channel: String,
    pub title: String,
    pub content: String,
    pub link: Option<String>,
    pub audience_id: Option<String>,
    pub scheduled_at: Option<String>,
}

/// Input for importing a contact into an audience.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContactImportInput {
    pub email: String,
    pub name: Option<String>,
    pub consent_status: Option<String>,
    pub source: Option<String>,
    pub consent_at: Option<String>,
    pub consent_version: Option<String>,
}

/// Repository managing CampaignLoop tables (`agencies`, `automation_policies`, `campaigns`,
/// `audiences`, `audience_contacts`, `consent_events`, `execution_jobs`, `metric_snapshots`).
#[derive(Clone)]
pub struct CampaignRepo {
    db: Database,
}

impl CampaignRepo {
    /// Creates a new `CampaignRepo`.
    pub fn new(db: Database) -> Self {
        Self { db }
    }

    /// Lists all agencies a user belongs to.
    pub fn list_agencies_for_user(&self, user_id: &str) -> AppResult<Vec<AgencyView>> {
        self.db.with_conn(|conn| {
            let mut stmt = conn
                .prepare(
                    "SELECT a.id, a.name, a.slug, m.role, a.created_at
                       FROM agency_memberships m
                       JOIN agencies a ON a.id = m.agency_id
                      WHERE m.user_id = ?1 ORDER BY a.created_at ASC",
                )
                .map_err(map_sqlite_err)?;
            let rows = stmt
                .query_map([user_id], |r| {
                    Ok(AgencyView {
                        id: r.get(0)?,
                        name: r.get(1)?,
                        slug: r.get(2)?,
                        role: r.get(3)?,
                        created_at: r.get(4)?,
                    })
                })
                .map_err(map_sqlite_err)?
                .collect::<Result<Vec<_>, _>>()
                .map_err(map_sqlite_err)?;
            Ok(rows)
        })
    }

    /// Creates a new agency and binds `user_id` as `'owner'`.
    pub fn create_agency(&self, user_id: &str, name: &str) -> AppResult<AgencyView> {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Err(AppError::validation("Agency name is required."));
        }
        let id = prefixed_id("agy");
        let base_slug = slugify(trimmed);
        let now = now_iso();
        let slug = self.db.transaction(|conn| {
            let mut slug = base_slug.clone();
            let mut suffix = 2u32;
            while conn
                .query_row("SELECT 1 FROM agencies WHERE slug = ?1", [&slug], |_| Ok(1))
                .optional()
                .map_err(map_sqlite_err)?
                .is_some()
            {
                slug = format!("{base_slug}-{suffix}");
                suffix += 1;
            }
            conn.execute(
                "INSERT INTO agencies (id, name, slug, created_at) VALUES (?1, ?2, ?3, ?4)",
                params![id, trimmed, slug, now],
            )
            .map_err(map_sqlite_err)?;
            conn.execute(
                "INSERT INTO agency_memberships (agency_id, user_id, role, created_at) VALUES (?1, ?2, 'owner', ?3)",
                params![id, user_id, now],
            )
            .map_err(map_sqlite_err)?;
            Ok(slug)
        })?;
        Ok(AgencyView {
            id,
            name: trimmed.to_string(),
            slug,
            role: "owner".to_string(),
            created_at: now,
        })
    }

    /// Checks a user's agency role for `agency_id`.
    pub fn agency_role(&self, agency_id: &str, user_id: &str) -> AppResult<Option<String>> {
        self.db.with_conn(|conn| {
            conn.query_row(
                "SELECT role FROM agency_memberships WHERE agency_id = ?1 AND user_id = ?2",
                params![agency_id, user_id],
                |r| r.get(0),
            )
            .optional()
            .map_err(map_sqlite_err)
        })
    }

    /// Checks a user's highest agency role for a client `company_id` via `agency_clients`.
    pub fn agency_role_for_company(
        &self,
        company_id: &str,
        user_id: &str,
    ) -> AppResult<Option<String>> {
        self.db.with_conn(|conn| {
            conn.query_row(
                "SELECT m.role FROM agency_clients ac
                   JOIN agency_memberships m ON m.agency_id = ac.agency_id
                  WHERE ac.company_id = ?1 AND m.user_id = ?2
                  ORDER BY CASE m.role
                    WHEN 'owner' THEN 0 WHEN 'admin' THEN 1 WHEN 'operator' THEN 2 ELSE 3 END ASC
                  LIMIT 1",
                params![company_id, user_id],
                |r| r.get(0),
            )
            .optional()
            .map_err(map_sqlite_err)
        })
    }

    /// Links a company to an agency as a managed client.
    pub fn link_agency_client(&self, agency_id: &str, company_id: &str) -> AppResult<()> {
        self.db.with_conn(|conn| {
            conn.execute(
                "INSERT OR IGNORE INTO agency_clients (agency_id, company_id, created_at) VALUES (?1, ?2, ?3)",
                params![agency_id, company_id, now_iso()],
            )
            .map_err(map_sqlite_err)?;
            Ok(())
        })
    }

    /// Lists client companies managed by an agency.
    pub fn list_agency_clients(
        &self,
        agency_id: &str,
        user_id: &str,
    ) -> AppResult<Vec<AgencyClientView>> {
        self.db.with_conn(|conn| {
            let mut stmt = conn
                .prepare(
                    "SELECT c.id, c.name, c.slug,
                            (SELECT role FROM memberships WHERE company_id = c.id AND user_id = ?2),
                            (SELECT COUNT(*) FROM campaigns WHERE company_id = c.id),
                            (SELECT COUNT(*) FROM campaigns WHERE company_id = c.id AND status IN ('scheduled','running')),
                            (SELECT COUNT(*) FROM execution_jobs WHERE company_id = c.id AND status IN ('queued','leased'))
                       FROM agency_clients ac
                       JOIN companies c ON c.id = ac.company_id
                      WHERE ac.agency_id = ?1 ORDER BY c.name ASC",
                )
                .map_err(map_sqlite_err)?;
            let rows = stmt
                .query_map(params![agency_id, user_id], |r| {
                    Ok(AgencyClientView {
                        id: r.get(0)?,
                        name: r.get(1)?,
                        slug: r.get(2)?,
                        role: r.get(3)?,
                        campaign_count: r.get(4)?,
                        active_campaigns: r.get(5)?,
                        queued_jobs: r.get(6)?,
                    })
                })
                .map_err(map_sqlite_err)?
                .collect::<Result<Vec<_>, _>>()
                .map_err(map_sqlite_err)?;
            Ok(rows)
        })
    }

    /// Loads or initializes the default safe (disabled) automation policy for `company_id`.
    pub fn get_policy(&self, company_id: &str) -> AppResult<AutomationPolicyView> {
        let now = now_iso();
        self.db.with_conn(|conn| {
            conn.execute(
                "INSERT OR IGNORE INTO automation_policies (company_id, updated_at) VALUES (?1, ?2)",
                params![company_id, now],
            )
            .map_err(map_sqlite_err)?;
            conn.query_row(
                "SELECT company_id, enabled, timezone, channels_json, max_posts_per_day,
                        max_emails_per_day, allowed_hosts_json, quiet_start, quiet_end,
                        kill_switch, version, updated_at
                   FROM automation_policies WHERE company_id = ?1",
                [company_id],
                row_to_policy,
            )
            .map_err(map_sqlite_err)
        })
    }

    /// Updates the company's automation policy and increments its optimistic version.
    #[allow(clippy::too_many_arguments)]
    pub fn update_policy(
        &self,
        company_id: &str,
        user_id: &str,
        enabled: Option<bool>,
        timezone: Option<&str>,
        channels: Option<&[String]>,
        max_posts_per_day: Option<i64>,
        max_emails_per_day: Option<i64>,
        allowed_hosts: Option<&[String]>,
        quiet_start: Option<Option<&str>>,
        quiet_end: Option<Option<&str>>,
        kill_switch: Option<bool>,
    ) -> AppResult<AutomationPolicyView> {
        let cur = self.get_policy(company_id)?;
        let next_enabled = enabled.unwrap_or(cur.enabled);
        let next_tz = timezone.unwrap_or(&cur.timezone);
        let next_channels = channels
            .map(|c| serde_json::to_string(c).unwrap_or_else(|_| "[]".to_string()))
            .unwrap_or_else(|| {
                serde_json::to_string(&cur.channels).unwrap_or_else(|_| "[]".to_string())
            });
        let next_posts = max_posts_per_day.unwrap_or(cur.max_posts_per_day).max(0);
        let next_emails = max_emails_per_day.unwrap_or(cur.max_emails_per_day).max(0);
        let next_hosts = allowed_hosts
            .map(|h| serde_json::to_string(h).unwrap_or_else(|_| "[]".to_string()))
            .unwrap_or_else(|| {
                serde_json::to_string(&cur.allowed_hosts).unwrap_or_else(|_| "[]".to_string())
            });
        let next_qs = match quiet_start {
            Some(opt) => opt.map(str::to_string),
            None => cur.quiet_start,
        };
        let next_qe = match quiet_end {
            Some(opt) => opt.map(str::to_string),
            None => cur.quiet_end,
        };
        let next_kill = kill_switch.unwrap_or(cur.kill_switch);
        let now = now_iso();

        self.db.with_conn(|conn| {
            conn.execute(
                "UPDATE automation_policies
                    SET enabled = ?1, timezone = ?2, channels_json = ?3, max_posts_per_day = ?4,
                        max_emails_per_day = ?5, allowed_hosts_json = ?6, quiet_start = ?7,
                        quiet_end = ?8, kill_switch = ?9, version = version + 1,
                        updated_by = ?10, updated_at = ?11
                  WHERE company_id = ?12",
                params![
                    if next_enabled { 1 } else { 0 },
                    next_tz,
                    next_channels,
                    next_posts,
                    next_emails,
                    next_hosts,
                    next_qs,
                    next_qe,
                    if next_kill { 1 } else { 0 },
                    user_id,
                    now,
                    company_id
                ],
            )
            .map_err(map_sqlite_err)?;
            Ok(())
        })?;
        self.get_policy(company_id)
    }

    /// Creates a draft campaign with its nested channel items.
    pub fn create_campaign(
        &self,
        company_id: &str,
        user_id: &str,
        name: &str,
        timezone: &str,
        objective: Option<&str>,
        items: &[CreateCampaignItemInput],
    ) -> AppResult<CampaignView> {
        let cid = new_id();
        let now = now_iso();
        self.db.transaction(|conn| {
            conn.execute(
                "INSERT INTO campaigns (id, company_id, name, status, timezone, objective, created_by, created_at, updated_at)
                 VALUES (?1, ?2, ?3, 'draft', ?4, ?5, ?6, ?7, ?7)",
                params![cid, company_id, name, timezone, objective, user_id, now],
            )
            .map_err(map_sqlite_err)?;
            for item in items {
                let iid = new_id();
                let idem = format!("ci_{iid}");
                conn.execute(
                    "INSERT INTO campaign_items
                       (id, company_id, campaign_id, channel, title, content, link, audience_id,
                        scheduled_at, status, idempotency_key, created_at, updated_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 'draft', ?10, ?11, ?11)",
                    params![
                        iid,
                        company_id,
                        cid,
                        item.channel,
                        item.title,
                        item.content,
                        item.link,
                        item.audience_id,
                        item.scheduled_at,
                        idem,
                        now
                    ],
                )
                .map_err(map_sqlite_err)?;
            }
            Ok(())
        })?;
        self.find_campaign(company_id, &cid)?
            .ok_or_else(|| AppError::internal("Created campaign not found."))
    }

    /// Finds a campaign with nested items.
    pub fn find_campaign(
        &self,
        company_id: &str,
        campaign_id: &str,
    ) -> AppResult<Option<CampaignView>> {
        let all = self.list_campaigns(company_id)?;
        Ok(all.into_iter().find(|c| c.id == campaign_id))
    }

    /// Lists campaigns and their items for `company_id`.
    pub fn list_campaigns(&self, company_id: &str) -> AppResult<Vec<CampaignView>> {
        self.db.with_conn(|conn| {
            let mut stmt = conn
                .prepare(
                    "SELECT id, company_id, name, status, timezone, objective, created_at, updated_at
                       FROM campaigns WHERE company_id = ?1 ORDER BY updated_at DESC",
                )
                .map_err(map_sqlite_err)?;
            let mut list: Vec<CampaignView> = stmt
                .query_map([company_id], |r| {
                    Ok(CampaignView {
                        id: r.get(0)?,
                        company_id: r.get(1)?,
                        name: r.get(2)?,
                        status: r.get(3)?,
                        timezone: r.get(4)?,
                        objective: r.get(5)?,
                        created_at: r.get(6)?,
                        updated_at: r.get(7)?,
                        items: Vec::new(),
                    })
                })
                .map_err(map_sqlite_err)?
                .collect::<Result<Vec<_>, _>>()
                .map_err(map_sqlite_err)?;

            for camp in &mut list {
                let mut istmt = conn
                    .prepare(
                        "SELECT id, channel, title, content, link, audience_id, scheduled_at,
                                status, provider_ref, idempotency_key, created_at, updated_at
                           FROM campaign_items WHERE company_id = ?1 AND campaign_id = ?2
                          ORDER BY created_at ASC",
                    )
                    .map_err(map_sqlite_err)?;
                camp.items = istmt
                    .query_map(params![company_id, camp.id.as_str()], |r| {
                        Ok(CampaignItemView {
                            id: r.get(0)?,
                            channel: r.get(1)?,
                            title: r.get(2)?,
                            content: r.get(3)?,
                            link: r.get(4)?,
                            audience_id: r.get(5)?,
                            scheduled_at: r.get(6)?,
                            status: r.get(7)?,
                            provider_ref: r.get(8)?,
                            idempotency_key: r.get(9)?,
                            created_at: r.get(10)?,
                            updated_at: r.get(11)?,
                        })
                    })
                    .map_err(map_sqlite_err)?
                    .collect::<Result<Vec<_>, _>>()
                    .map_err(map_sqlite_err)?;
            }
            Ok(list)
        })
    }

    /// Activates a campaign and enqueues `execution_jobs` for each item (per opted-in contact for email).
    pub fn activate_campaign(
        &self,
        company_id: &str,
        campaign_id: &str,
    ) -> AppResult<CampaignView> {
        let camp = self
            .find_campaign(company_id, campaign_id)?
            .ok_or_else(|| AppError::not_found("Campaign not found."))?;
        let now = now_iso();
        self.db.transaction(|conn| {
            conn.execute(
                "UPDATE campaigns SET status = 'running', updated_at = ?1 WHERE company_id = ?2 AND id = ?3",
                params![now, company_id, campaign_id],
            )
            .map_err(map_sqlite_err)?;
            for item in &camp.items {
                let run_at = item.scheduled_at.as_deref().unwrap_or(&now);
                conn.execute(
                    "UPDATE campaign_items SET status = 'scheduled', updated_at = ?1 WHERE id = ?2",
                    params![now, item.id],
                )
                .map_err(map_sqlite_err)?;
                if item.channel == "email" {
                    if let Some(ref aud_id) = item.audience_id {
                        let mut cstmt = conn
                            .prepare(
                                "SELECT id FROM audience_contacts
                                  WHERE company_id = ?1 AND audience_id = ?2 AND consent_status = 'opted_in'",
                            )
                            .map_err(map_sqlite_err)?;
                        let contacts: Vec<String> = cstmt
                            .query_map(params![company_id, aud_id], |r| r.get(0))
                            .map_err(map_sqlite_err)?
                            .collect::<Result<_, _>>()
                            .map_err(map_sqlite_err)?;
                        for contact_id in contacts {
                            let idem = format!("job:{}:{}", item.id, contact_id);
                            conn.execute(
                                "INSERT OR IGNORE INTO execution_jobs
                                   (id, company_id, campaign_item_id, contact_id, status, run_at,
                                    attempts, idempotency_key, created_at, updated_at)
                                 VALUES (?1, ?2, ?3, ?4, 'queued', ?5, 0, ?6, ?7, ?7)",
                                params![new_id(), company_id, item.id, contact_id, run_at, idem, now],
                            )
                            .map_err(map_sqlite_err)?;
                        }
                    }
                } else {
                    let idem = format!("job:{}", item.id);
                    conn.execute(
                        "INSERT OR IGNORE INTO execution_jobs
                           (id, company_id, campaign_item_id, contact_id, status, run_at,
                            attempts, idempotency_key, created_at, updated_at)
                         VALUES (?1, ?2, ?3, NULL, 'queued', ?4, 0, ?5, ?6, ?6)",
                        params![new_id(), company_id, item.id, run_at, idem, now],
                    )
                    .map_err(map_sqlite_err)?;
                }
            }
            Ok(())
        })?;
        self.find_campaign(company_id, campaign_id)?
            .ok_or_else(|| AppError::not_found("Campaign not found."))
    }

    /// Pauses or resumes a campaign.
    pub fn set_campaign_status(
        &self,
        company_id: &str,
        campaign_id: &str,
        status: &str,
    ) -> AppResult<CampaignView> {
        let now = now_iso();
        self.db.with_conn(|conn| {
            let changed = conn
                .execute(
                    "UPDATE campaigns SET status = ?1, updated_at = ?2 WHERE company_id = ?3 AND id = ?4",
                    params![status, now, company_id, campaign_id],
                )
                .map_err(map_sqlite_err)?;
            if changed == 0 {
                return Err(AppError::not_found("Campaign not found."));
            }
            Ok(())
        })?;
        self.find_campaign(company_id, campaign_id)?
            .ok_or_else(|| AppError::not_found("Campaign not found."))
    }

    /// Creates an audience list for email campaigns.
    pub fn create_audience(&self, company_id: &str, name: &str) -> AppResult<AudienceView> {
        let id = new_id();
        let now = now_iso();
        self.db.with_conn(|conn| {
            conn.execute(
                "INSERT INTO audiences (id, company_id, name, created_at) VALUES (?1, ?2, ?3, ?4)",
                params![id, company_id, name.trim(), now],
            )
            .map_err(map_sqlite_err)?;
            Ok(AudienceView {
                id,
                name: name.trim().to_string(),
                contact_count: 0,
                opted_in_count: 0,
                unsubscribed_count: 0,
                created_at: now,
            })
        })
    }

    /// Lists all audiences and consent counts for `company_id`.
    pub fn list_audiences(&self, company_id: &str) -> AppResult<Vec<AudienceView>> {
        self.db.with_conn(|conn| {
            let mut stmt = conn
                .prepare(
                    "SELECT a.id, a.name, a.created_at,
                            (SELECT COUNT(*) FROM audience_contacts WHERE audience_id = a.id),
                            (SELECT COUNT(*) FROM audience_contacts WHERE audience_id = a.id AND consent_status = 'opted_in'),
                            (SELECT COUNT(*) FROM audience_contacts WHERE audience_id = a.id AND consent_status = 'unsubscribed')
                       FROM audiences a WHERE a.company_id = ?1 ORDER BY a.created_at DESC",
                )
                .map_err(map_sqlite_err)?;
            let rows = stmt
                .query_map([company_id], |r| {
                    Ok(AudienceView {
                        id: r.get(0)?,
                        name: r.get(1)?,
                        created_at: r.get(2)?,
                        contact_count: r.get(3)?,
                        opted_in_count: r.get(4)?,
                        unsubscribed_count: r.get(5)?,
                    })
                })
                .map_err(map_sqlite_err)?
                .collect::<Result<Vec<_>, _>>()
                .map_err(map_sqlite_err)?;
            Ok(rows)
        })
    }

    /// Lists contacts inside an audience.
    pub fn list_audience_contacts(
        &self,
        company_id: &str,
        audience_id: &str,
    ) -> AppResult<Vec<AudienceContactView>> {
        self.db.with_conn(|conn| {
            let mut stmt = conn
                .prepare(
                    "SELECT id, audience_id, email, name, consent_status, source, consent_at, unsubscribed_at
                       FROM audience_contacts WHERE company_id = ?1 AND audience_id = ?2
                      ORDER BY created_at DESC",
                )
                .map_err(map_sqlite_err)?;
            let rows = stmt
                .query_map(params![company_id, audience_id], |r| {
                    Ok(AudienceContactView {
                        id: r.get(0)?,
                        audience_id: r.get(1)?,
                        email: r.get(2)?,
                        name: r.get(3)?,
                        consent_status: r.get(4)?,
                        source: r.get(5)?,
                        consent_at: r.get(6)?,
                        unsubscribed_at: r.get(7)?,
                    })
                })
                .map_err(map_sqlite_err)?
                .collect::<Result<Vec<_>, _>>()
                .map_err(map_sqlite_err)?;
            Ok(rows)
        })
    }

    /// Imports contacts into an audience, recording immutable `consent_events`.
    pub fn import_contacts(
        &self,
        company_id: &str,
        audience_id: &str,
        contacts: &[ContactImportInput],
    ) -> AppResult<(usize, usize)> {
        let now = now_iso();
        self.db.transaction(|conn| {
            let exists: Option<String> = conn
                .query_row(
                    "SELECT id FROM audiences WHERE company_id = ?1 AND id = ?2",
                    params![company_id, audience_id],
                    |r| r.get(0),
                )
                .optional()
                .map_err(map_sqlite_err)?;
            if exists.is_none() {
                return Err(AppError::not_found("Audience not found."));
            }
            let mut imported = 0usize;
            let mut skipped = 0usize;
            for c in contacts {
                let email = c.email.trim().to_ascii_lowercase();
                if !email.contains('@') {
                    skipped += 1;
                    continue;
                }
                let status = match c.consent_status.as_deref() {
                    Some("opted_in") => "opted_in",
                    Some("unsubscribed") => "unsubscribed",
                    _ => "unknown",
                };
                let cid = new_id();
                let source = c.source.as_deref().unwrap_or("import");
                let changed = conn
                    .execute(
                        "INSERT INTO audience_contacts
                           (id, company_id, audience_id, email, name, consent_status, source,
                            consent_at, consent_version, created_at, updated_at)
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?10)
                         ON CONFLICT (audience_id, email) DO UPDATE SET
                           name = COALESCE(excluded.name, audience_contacts.name),
                           consent_status = CASE WHEN audience_contacts.consent_status = 'unsubscribed' THEN 'unsubscribed' ELSE excluded.consent_status END,
                           updated_at = excluded.updated_at",
                        params![
                            cid,
                            company_id,
                            audience_id,
                            email,
                            c.name,
                            status,
                            source,
                            c.consent_at,
                            c.consent_version,
                            now
                        ],
                    )
                    .map_err(map_sqlite_err)?;
                if changed > 0 {
                    let stored_id: String = conn
                        .query_row(
                            "SELECT id FROM audience_contacts WHERE audience_id = ?1 AND email = ?2",
                            params![audience_id, email],
                            |r| r.get(0),
                        )
                        .map_err(map_sqlite_err)?;
                    conn.execute(
                        "INSERT INTO consent_events (id, company_id, contact_id, kind, source, occurred_at, metadata_json)
                         VALUES (?1, ?2, ?3, 'imported', ?4, ?5, NULL)",
                        params![new_id(), company_id, stored_id, source, now],
                    )
                    .map_err(map_sqlite_err)?;
                    imported += 1;
                }
            }
            Ok((imported, skipped))
        })
    }

    /// Marks a contact unsubscribed across all audiences for `company_id` and records a consent event.
    pub fn unsubscribe_contact(&self, company_id: &str, contact_id: &str) -> AppResult<bool> {
        let now = now_iso();
        self.db.transaction(|conn| {
            let email: Option<String> = conn
                .query_row(
                    "SELECT email FROM audience_contacts WHERE company_id = ?1 AND id = ?2",
                    params![company_id, contact_id],
                    |r| r.get(0),
                )
                .optional()
                .map_err(map_sqlite_err)?;
            let Some(email) = email else {
                return Ok(false);
            };
            conn.execute(
                "UPDATE audience_contacts
                    SET consent_status = 'unsubscribed', unsubscribed_at = ?1, updated_at = ?1
                  WHERE company_id = ?2 AND email = ?3",
                params![now, company_id, email],
            )
            .map_err(map_sqlite_err)?;
            conn.execute(
                "INSERT INTO consent_events (id, company_id, contact_id, kind, source, occurred_at, metadata_json)
                 VALUES (?1, ?2, ?3, 'unsubscribe', 'public_link', ?4, NULL)",
                params![new_id(), company_id, contact_id, now],
            )
            .map_err(map_sqlite_err)?;
            Ok(true)
        })
    }

    /// Lists execution jobs for a company.
    pub fn list_execution_jobs(
        &self,
        company_id: &str,
        limit: usize,
    ) -> AppResult<Vec<ExecutionJobView>> {
        self.db.with_conn(|conn| {
            let mut stmt = conn
                .prepare(
                    "SELECT id, company_id, campaign_item_id, contact_id, status, run_at,
                            attempts, provider_request_id, error, updated_at
                       FROM execution_jobs WHERE company_id = ?1
                      ORDER BY updated_at DESC LIMIT ?2",
                )
                .map_err(map_sqlite_err)?;
            let rows = stmt
                .query_map(params![company_id, limit as i64], row_to_exec_job)
                .map_err(map_sqlite_err)?
                .collect::<Result<Vec<_>, _>>()
                .map_err(map_sqlite_err)?;
            Ok(rows)
        })
    }

    /// Lists execution attempts for a job.
    pub fn list_execution_attempts(
        &self,
        company_id: &str,
        job_id: &str,
    ) -> AppResult<Vec<ExecutionAttemptView>> {
        self.db.with_conn(|conn| {
            let mut stmt = conn
                .prepare(
                    "SELECT id, job_id, attempt, status, provider_request_id, error, started_at, finished_at
                       FROM execution_attempts WHERE company_id = ?1 AND job_id = ?2
                      ORDER BY attempt ASC",
                )
                .map_err(map_sqlite_err)?;
            let rows = stmt
                .query_map(params![company_id, job_id], |r| {
                    Ok(ExecutionAttemptView {
                        id: r.get(0)?,
                        job_id: r.get(1)?,
                        attempt: r.get(2)?,
                        status: r.get(3)?,
                        provider_request_id: r.get(4)?,
                        error: r.get(5)?,
                        started_at: r.get(6)?,
                        finished_at: r.get(7)?,
                    })
                })
                .map_err(map_sqlite_err)?
                .collect::<Result<Vec<_>, _>>()
                .map_err(map_sqlite_err)?;
            Ok(rows)
        })
    }

    /// Atomically leases up to `limit` due or expired-lease execution jobs for worker processing.
    pub fn lease_due_jobs(&self, limit: usize, lease_ms: i64) -> AppResult<Vec<ExecutionJobView>> {
        let now = Utc::now();
        let now_s = now.to_rfc3339_opts(SecondsFormat::Millis, true);
        let lease_until =
            (now + Duration::milliseconds(lease_ms)).to_rfc3339_opts(SecondsFormat::Millis, true);
        self.db.transaction(|conn| {
            let mut stmt = conn
                .prepare(
                    "SELECT j.id, j.company_id, j.campaign_item_id, j.contact_id, j.status, j.run_at,
                            j.attempts, j.provider_request_id, j.error, j.updated_at
                       FROM execution_jobs j
                       JOIN campaign_items ci ON ci.id = j.campaign_item_id
                       JOIN campaigns c ON c.id = ci.campaign_id
                      WHERE c.status IN ('scheduled','running')
                        AND ((j.status = 'queued' AND j.run_at <= ?1)
                             OR (j.status = 'leased' AND j.lease_until IS NOT NULL AND j.lease_until <= ?1))
                      ORDER BY j.run_at ASC LIMIT ?2",
                )
                .map_err(map_sqlite_err)?;
            let mut jobs: Vec<ExecutionJobView> = stmt
                .query_map(params![now_s, limit as i64], row_to_exec_job)
                .map_err(map_sqlite_err)?
                .collect::<Result<Vec<_>, _>>()
                .map_err(map_sqlite_err)?;

            for job in &mut jobs {
                conn.execute(
                    "UPDATE execution_jobs
                        SET status = 'leased', lease_until = ?1, attempts = attempts + 1, updated_at = ?2
                      WHERE id = ?3",
                    params![lease_until, now_s, job.id],
                )
                .map_err(map_sqlite_err)?;
                job.status = "leased".to_string();
                job.attempts += 1;
            }
            Ok(jobs)
        })
    }

    /// Lists metric snapshots for `company_id`.
    pub fn list_metrics(
        &self,
        company_id: &str,
        limit: usize,
    ) -> AppResult<Vec<MetricSnapshotView>> {
        self.db.with_conn(|conn| {
            let mut stmt = conn
                .prepare(
                    "SELECT id, campaign_item_id, channel, metric_date, metrics_json, created_at
                       FROM metric_snapshots WHERE company_id = ?1
                      ORDER BY metric_date DESC, created_at DESC LIMIT ?2",
                )
                .map_err(map_sqlite_err)?;
            let rows = stmt
                .query_map(params![company_id, limit as i64], |r| {
                    let raw: String = r.get(4)?;
                    let metrics: Value =
                        serde_json::from_str(&raw).unwrap_or(Value::Object(Default::default()));
                    Ok(MetricSnapshotView {
                        id: r.get(0)?,
                        campaign_item_id: r.get(1)?,
                        channel: r.get(2)?,
                        metric_date: r.get(3)?,
                        metrics,
                        created_at: r.get(5)?,
                    })
                })
                .map_err(map_sqlite_err)?
                .collect::<Result<Vec<_>, _>>()
                .map_err(map_sqlite_err)?;
            Ok(rows)
        })
    }

    /// Looks up a contact's email address and consent status for `company_id`.
    pub fn find_contact_email_and_consent(
        &self,
        company_id: &str,
        contact_id: &str,
    ) -> AppResult<Option<(String, String)>> {
        self.db.with_conn(|conn| {
            conn.query_row(
                "SELECT email, consent_status FROM audience_contacts WHERE company_id = ?1 AND id = ?2",
                params![company_id, contact_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(map_sqlite_err)
        })
    }

    /// Re-queues an execution job for retry at `next_run_at` with an error message.
    pub fn reschedule_execution_job(
        &self,
        job_id: &str,
        next_run_at: &str,
        err_msg: &str,
    ) -> AppResult<()> {
        let now = now_iso();
        self.db.with_conn(|conn| {
            conn.execute(
                "UPDATE execution_jobs
                    SET status = 'queued', run_at = ?1, lease_until = NULL, error = ?2, updated_at = ?3
                  WHERE id = ?4",
                params![next_run_at, err_msg, now, job_id],
            )
            .map_err(map_sqlite_err)?;
            Ok(())
        })
    }

    /// Persists the final status of an execution job and records an execution attempt row.
    pub fn record_execution_job_outcome(
        &self,
        company_id: &str,
        job_id: &str,
        attempt: i64,
        status: &str,
        provider_req_id: Option<&str>,
        error: Option<&str>,
    ) -> AppResult<()> {
        let now = now_iso();
        self.db.transaction(|conn| {
            conn.execute(
                "UPDATE execution_jobs
                    SET status = ?1, lease_until = NULL, provider_request_id = COALESCE(?2, provider_request_id),
                        error = ?3, updated_at = ?4
                  WHERE id = ?5",
                params![status, provider_req_id, error, now, job_id],
            )
            .map_err(map_sqlite_err)?;
            conn.execute(
                "INSERT OR REPLACE INTO execution_attempts
                   (id, company_id, job_id, attempt, status, provider_request_id, error, started_at, finished_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?8)",
                params![
                    new_id(),
                    company_id,
                    job_id,
                    attempt,
                    status,
                    provider_req_id,
                    error,
                    now
                ],
            )
            .map_err(map_sqlite_err)?;
            Ok(())
        })
    }
}

fn row_to_policy(r: &rusqlite::Row<'_>) -> rusqlite::Result<AutomationPolicyView> {
    let ch_json: String = r.get(3)?;
    let host_json: String = r.get(6)?;
    Ok(AutomationPolicyView {
        company_id: r.get(0)?,
        enabled: r.get::<_, i64>(1)? == 1,
        timezone: r.get(2)?,
        channels: serde_json::from_str(&ch_json).unwrap_or_default(),
        max_posts_per_day: r.get(4)?,
        max_emails_per_day: r.get(5)?,
        allowed_hosts: serde_json::from_str(&host_json).unwrap_or_default(),
        quiet_start: r.get(7)?,
        quiet_end: r.get(8)?,
        kill_switch: r.get::<_, i64>(9)? == 1,
        version: r.get(10)?,
        updated_at: r.get(11)?,
    })
}

fn row_to_exec_job(r: &rusqlite::Row<'_>) -> rusqlite::Result<ExecutionJobView> {
    Ok(ExecutionJobView {
        id: r.get(0)?,
        company_id: r.get(1)?,
        campaign_item_id: r.get(2)?,
        contact_id: r.get(3)?,
        status: r.get(4)?,
        run_at: r.get(5)?,
        attempts: r.get(6)?,
        provider_request_id: r.get(7)?,
        error: r.get(8)?,
        updated_at: r.get(9)?,
    })
}
