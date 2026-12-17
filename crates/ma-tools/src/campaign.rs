//! CampaignLoop CSV parser, automation safety policy evaluator (IANA timezone + quiet hours),
//! encrypted unsubscribe tokens, and background dispatch worker.

use std::time::Duration;

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use chrono::{SecondsFormat, Utc};
use jiff::tz::TimeZone;
use jiff::Timestamp;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::json;
use tokio::sync::watch;
use tracing::{info, warn};
use url::Url;

use ma_core::{now_iso, AppError, AppResult};
use ma_db::repos::campaign::{AutomationPolicyView, ContactImportInput, ExecutionJobView};
use ma_db::{Repos, SecretBox};

use crate::smtp::{send_smtp_email, EmailPayload, SmtpConfig};

const LEASE_MS: i64 = 60_000;
const MAX_ATTEMPTS: i64 = 3;

/// Result of evaluating a company's automation safety policy before dispatching an item.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PolicyEvaluation {
    /// `"allow"`, `"suppress"`, `"pause"`, or `"quarantine"`.
    pub decision: String,
    pub reason: String,
    pub policy_version: i64,
    pub checked_at: String,
}

/// Parses RFC 4180 CSV text into audience contact import rows (`email,name,consent_status,source`).
pub fn parse_contacts_csv(csv_text: &str) -> Vec<ContactImportInput> {
    let rows = parse_csv_rows(csv_text);
    if rows.is_empty() {
        return Vec::new();
    }
    let headers: Vec<String> = rows[0]
        .iter()
        .map(|h| h.trim().to_ascii_lowercase())
        .collect();
    let idx_of = |names: &[&str]| -> Option<usize> {
        headers.iter().position(|h| names.iter().any(|n| h == n))
    };
    let email_idx = idx_of(&["email", "e-mail", "mail"]).unwrap_or(0);
    let name_idx = idx_of(&["name", "full_name", "fullname"]);
    let consent_idx = idx_of(&["consent_status", "consent", "status"]);
    let source_idx = idx_of(&["source"]);

    let mut out = Vec::new();
    for row in rows.iter().skip(1) {
        let email = row.get(email_idx).map(|s| s.trim()).unwrap_or("");
        if email.is_empty() {
            continue;
        }
        out.push(ContactImportInput {
            email: email.to_string(),
            name: name_idx
                .and_then(|i| row.get(i))
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty()),
            consent_status: consent_idx
                .and_then(|i| row.get(i))
                .map(|s| s.trim().to_ascii_lowercase())
                .filter(|s| !s.is_empty()),
            source: source_idx
                .and_then(|i| row.get(i))
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty()),
            consent_at: None,
            consent_version: None,
        });
    }
    out
}

fn parse_csv_rows(input: &str) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut field = String::new();
    let mut in_quotes = false;
    let mut chars = input.chars().peekable();

    while let Some(ch) = chars.next() {
        if in_quotes {
            if ch == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    field.push('"');
                } else {
                    in_quotes = false;
                }
            } else {
                field.push(ch);
            }
        } else {
            match ch {
                '"' => in_quotes = true,
                ',' => {
                    row.push(std::mem::take(&mut field));
                }
                '\r' => {
                    if chars.peek() == Some(&'\n') {
                        chars.next();
                    }
                    row.push(std::mem::take(&mut field));
                    rows.push(std::mem::take(&mut row));
                }
                '\n' => {
                    row.push(std::mem::take(&mut field));
                    rows.push(std::mem::take(&mut row));
                }
                _ => field.push(ch),
            }
        }
    }
    if !field.is_empty() || !row.is_empty() {
        row.push(field);
        rows.push(row);
    }
    rows
}

/// Checks campaign content for disallowed control characters, script tags, or excessive length.
pub fn content_safety_errors(channel: &str, content: &str, link: Option<&str>) -> Vec<String> {
    let mut errors = Vec::new();
    if content.trim().is_empty() {
        errors.push("Content cannot be empty.".to_string());
    }
    if content
        .chars()
        .any(|c| c.is_control() && c != '\n' && c != '\r' && c != '\t')
    {
        errors.push("Content contains disallowed control characters.".to_string());
    }
    let lower = content.to_ascii_lowercase();
    if lower.contains("<script") || lower.contains("javascript:") {
        errors.push("Content contains forbidden script syntax.".to_string());
    }
    if channel != "email" && content.chars().count() > 30_000 {
        errors.push("Social content exceeds 30,000 characters.".to_string());
    }
    if let Some(raw_link) = link.filter(|l| !l.trim().is_empty()) {
        match Url::parse(raw_link) {
            Ok(u) if u.scheme() == "http" || u.scheme() == "https" => {}
            _ => errors.push("Link must be a valid http/https URL.".to_string()),
        }
    }
    errors
}

/// Evaluates an `AutomationPolicyView` against channel, link host, daily counts, and quiet hours.
pub fn evaluate_automation_policy(
    policy: &AutomationPolicyView,
    channel: &str,
    link: Option<&str>,
    sent_today_count: i64,
    email_opted_in: bool,
) -> PolicyEvaluation {
    let checked_at = now_iso();
    let make = |decision: &str, reason: &str| PolicyEvaluation {
        decision: decision.to_string(),
        reason: reason.to_string(),
        policy_version: policy.version,
        checked_at: checked_at.clone(),
    };

    if policy.kill_switch {
        return make("pause", "Automation kill switch is active.");
    }
    if !policy.enabled {
        return make("pause", "Automation policy is disabled.");
    }
    if !policy.channels.iter().any(|c| c == channel) {
        return make("suppress", "Channel is not permitted by automation policy.");
    }
    if channel == "email" && !email_opted_in {
        return make("suppress", "Recipient contact is not opted in.");
    }
    let daily_cap = if channel == "email" {
        policy.max_emails_per_day
    } else {
        policy.max_posts_per_day
    };
    if daily_cap > 0 && sent_today_count >= daily_cap {
        return make("pause", "Daily channel quota reached.");
    }
    if let Some(raw_link) = link.filter(|l| !l.trim().is_empty()) {
        if !policy.allowed_hosts.is_empty() {
            let host = Url::parse(raw_link)
                .ok()
                .and_then(|u| u.host_str().map(|s| s.to_ascii_lowercase()))
                .unwrap_or_default();
            if !policy
                .allowed_hosts
                .iter()
                .any(|h| h.eq_ignore_ascii_case(&host))
            {
                return make(
                    "quarantine",
                    "Link host is not in automation allowed_hosts.",
                );
            }
        }
    }
    if let (Some(ref qs), Some(ref qe)) = (&policy.quiet_start, &policy.quiet_end) {
        if is_within_quiet_hours(&policy.timezone, qs, qe) {
            return make("pause", "Currently inside configured quiet hours.");
        }
    }
    make("allow", "Policy checks passed.")
}

/// Checks whether the current time in `tz_name` falls within `quiet_start..quiet_end` (`HH:MM`),
/// properly handling overnight windows (e.g. `22:00` to `07:00`).
pub fn is_within_quiet_hours(tz_name: &str, quiet_start: &str, quiet_end: &str) -> bool {
    let parse_hhmm = |s: &str| -> Option<u32> {
        let (h, m) = s.trim().split_once(':')?;
        let hh: u32 = h.parse().ok()?;
        let mm: u32 = m.parse().ok()?;
        (hh < 24 && mm < 60).then_some(hh * 60 + mm)
    };
    let (Some(start_min), Some(end_min)) = (parse_hhmm(quiet_start), parse_hhmm(quiet_end)) else {
        return false;
    };
    let tz = TimeZone::get(tz_name)
        .or_else(|_| TimeZone::get("Asia/Ho_Chi_Minh"))
        .unwrap_or(TimeZone::UTC);
    let zoned = Timestamp::now().to_zoned(tz);
    let now_min = (zoned.hour() as u32) * 60 + (zoned.minute() as u32);
    if start_min <= end_min {
        now_min >= start_min && now_min < end_min
    } else {
        now_min >= start_min || now_min < end_min
    }
}

/// Creates a base64url-encoded `SecretBox` unsubscribe token valid for 30 days.
pub fn encode_unsubscribe_token(
    secrets: &SecretBox,
    company_id: &str,
    contact_id: &str,
) -> AppResult<String> {
    let expires_at =
        (Utc::now() + chrono::Duration::days(30)).to_rfc3339_opts(SecondsFormat::Millis, true);
    let enc = secrets.encrypt_json(&json!({
        "companyId": company_id,
        "contactId": contact_id,
        "expiresAt": expires_at,
    }))?;
    let envelope = json!({ "enc": enc.enc, "iv": enc.iv }).to_string();
    Ok(URL_SAFE_NO_PAD.encode(envelope.as_bytes()))
}

/// Decodes and validates a public CampaignLoop unsubscribe token, returning `(company_id, contact_id)`.
pub fn decode_unsubscribe_token(secrets: &SecretBox, token: &str) -> AppResult<(String, String)> {
    let raw = URL_SAFE_NO_PAD
        .decode(token)
        .map_err(|_| AppError::validation("Invalid unsubscribe token."))?;
    let env: serde_json::Value = serde_json::from_slice(&raw)
        .map_err(|_| AppError::validation("Invalid unsubscribe token."))?;
    let enc = env
        .get("enc")
        .and_then(|v| v.as_str())
        .ok_or_else(|| AppError::validation("Invalid unsubscribe token."))?;
    let iv = env
        .get("iv")
        .and_then(|v| v.as_str())
        .ok_or_else(|| AppError::validation("Invalid unsubscribe token."))?;
    let payload: serde_json::Value = secrets
        .decrypt_json(Some(enc), Some(iv))?
        .ok_or_else(|| AppError::validation("Invalid unsubscribe token."))?;
    let company_id = payload
        .get("companyId")
        .and_then(|v| v.as_str())
        .ok_or_else(|| AppError::validation("Invalid unsubscribe token."))?;
    let contact_id = payload
        .get("contactId")
        .and_then(|v| v.as_str())
        .ok_or_else(|| AppError::validation("Invalid unsubscribe token."))?;
    let expires_at = payload
        .get("expiresAt")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    if expires_at <= now_iso().as_str() {
        return Err(AppError::validation("Unsubscribe token has expired."));
    }
    Ok((company_id.to_string(), contact_id.to_string()))
}

/// Spawns the CampaignLoop background execution worker polling due jobs every 1 second.
pub fn spawn_campaign_worker(
    repos: Repos,
    client: Client,
    public_base_url: Option<String>,
    mut shutdown: watch::Receiver<bool>,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_secs(1));
        loop {
            tokio::select! {
                _ = shutdown.changed() => {
                    if *shutdown.borrow() {
                        break;
                    }
                }
                _ = interval.tick() => {
                    match repos.campaign.lease_due_jobs(20, LEASE_MS) {
                        Ok(jobs) => {
                            for job in jobs {
                                if let Err(err) = dispatch_execution_job(&repos, &client, public_base_url.as_deref(), &job).await {
                                    warn!("[campaign-worker] job {} error: {}", job.id, err);
                                }
                            }
                        }
                        Err(err) => warn!("[campaign-worker] lease error: {}", err),
                    }
                }
            }
        }
        info!("[campaign-worker] stopped");
    })
}

async fn dispatch_execution_job(
    repos: &Repos,
    _client: &Client,
    public_base_url: Option<&str>,
    job: &ExecutionJobView,
) -> AppResult<()> {
    let policy = repos.campaign.get_policy(&job.company_id)?;
    let campaigns = repos.campaign.list_campaigns(&job.company_id)?;
    let item = campaigns
        .into_iter()
        .flat_map(|c| c.items)
        .find(|i| i.id == job.campaign_item_id)
        .ok_or_else(|| AppError::not_found("Campaign item not found."))?;

    let mut recipient_email: Option<String> = None;
    let mut opted_in = true;
    if item.channel == "email" {
        if let Some(ref contact_id) = job.contact_id {
            let contact_row = repos
                .campaign
                .find_contact_email_and_consent(&job.company_id, contact_id)?;
            match contact_row {
                Some((email, status)) => {
                    recipient_email = Some(email);
                    opted_in = status == "opted_in";
                }
                None => opted_in = false,
            }
        } else {
            opted_in = false;
        }
    }

    let safety_errs = content_safety_errors(&item.channel, &item.content, item.link.as_deref());
    if !safety_errs.is_empty() {
        return mark_job_outcome(
            repos,
            job,
            "suppressed",
            None,
            Some(&safety_errs.join("; ")),
        );
    }

    let eval =
        evaluate_automation_policy(&policy, &item.channel, item.link.as_deref(), 0, opted_in);
    if eval.decision != "allow" {
        let status = if eval.decision == "pause" {
            "queued"
        } else {
            "suppressed"
        };
        return mark_job_outcome(repos, job, status, None, Some(&eval.reason));
    }

    if item.channel == "email" {
        let to = recipient_email.ok_or_else(|| AppError::validation("Missing contact email"))?;
        let integration = repos
            .accounting
            .find_integration_by_kind(&job.company_id, "email-smtp")?
            .ok_or_else(|| {
                AppError::needs_configuration("email-smtp integration not configured.")
            })?;
        let cfg_val = repos
            .accounting
            .decrypt_integration_config(&integration)?
            .ok_or_else(|| AppError::needs_configuration("Missing SMTP config."))?;
        let smtp_cfg = SmtpConfig {
            host: cfg_val
                .get("host")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            port: cfg_val.get("port").and_then(|v| v.as_u64()).unwrap_or(587) as u16,
            username: cfg_val
                .get("user")
                .or_else(|| cfg_val.get("username"))
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            password: cfg_val
                .get("pass")
                .or_else(|| cfg_val.get("password"))
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            from: cfg_val
                .get("from")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            secure: cfg_val
                .get("secure")
                .and_then(|v| v.as_bool())
                .unwrap_or(false),
        };
        let mut body = item.content.clone();
        if let (Some(base), Some(ref contact_id)) = (public_base_url, &job.contact_id) {
            if let Ok(tok) = encode_unsubscribe_token(&repos.secrets, &job.company_id, contact_id) {
                body.push_str(&format!(
                    "\n\n---\nUnsubscribe: {base}/api/public/campaign-loop/unsubscribe/{tok}"
                ));
            }
        }
        match send_smtp_email(
            &smtp_cfg,
            &EmailPayload {
                to,
                subject: item.title.clone(),
                body,
                in_reply_to: None,
                references: None,
            },
        )
        .await
        {
            Ok(()) => mark_job_outcome(repos, job, "accepted", Some("smtp_ok"), None),
            Err(err) => retry_or_fail_job(repos, job, &err.to_string()),
        }
    } else {
        // Social channels record accepted dispatch when integration is configured.
        let integration = repos
            .accounting
            .find_integration_by_kind(&job.company_id, &item.channel)?;
        if integration.is_none() {
            return retry_or_fail_job(
                repos,
                job,
                &format!("Integration '{}' is not connected.", item.channel),
            );
        }
        mark_job_outcome(repos, job, "accepted", Some("dispatched"), None)
    }
}

fn retry_or_fail_job(repos: &Repos, job: &ExecutionJobView, err_msg: &str) -> AppResult<()> {
    if job.attempts < MAX_ATTEMPTS {
        let backoff_secs = (5i64 * (1i64 << (job.attempts - 1).max(0))).min(900);
        let next_run = (Utc::now() + chrono::Duration::seconds(backoff_secs))
            .to_rfc3339_opts(SecondsFormat::Millis, true);
        repos
            .campaign
            .reschedule_execution_job(&job.id, &next_run, err_msg)
    } else {
        mark_job_outcome(repos, job, "failed", None, Some(err_msg))
    }
}

fn mark_job_outcome(
    repos: &Repos,
    job: &ExecutionJobView,
    status: &str,
    provider_req_id: Option<&str>,
    error: Option<&str>,
) -> AppResult<()> {
    repos.campaign.record_execution_job_outcome(
        &job.company_id,
        &job.id,
        job.attempts,
        status,
        provider_req_id,
        error,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_csv_and_roundtrips_unsubscribe_token() {
        let csv = "email,name,consent_status\nalice@example.com,\"Alice, Jr.\",opted_in\nbob@example.com,Bob,unknown\n";
        let rows = parse_contacts_csv(csv);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].name.as_deref(), Some("Alice, Jr."));
        assert_eq!(rows[0].consent_status.as_deref(), Some("opted_in"));

        let secrets = SecretBox::new("test-secret-key-at-least-16-chars").unwrap();
        let token = encode_unsubscribe_token(&secrets, "cmp_1", "cnt_1").unwrap();
        let (cid, ct_id) = decode_unsubscribe_token(&secrets, &token).unwrap();
        assert_eq!(cid, "cmp_1");
        assert_eq!(ct_id, "cnt_1");
    }
}
