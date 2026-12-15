//! OAuth app credentials, PKCE state tokens, and integration resource selection repository.

use chrono::{Duration, SecondsFormat, Utc};
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use ma_core::{new_id, now_iso, sha256_hex, AppResult};

use crate::crypto::SecretBox;
use crate::database::{map_sqlite_err, Database};

/// Decrypted OAuth application client credentials for a company and provider (`google|meta|linkedin`).
#[derive(Debug, Clone)]
pub struct OAuthAppCredentials {
    pub id: String,
    pub company_id: String,
    pub provider: String,
    pub name: Option<String>,
    pub client_id: String,
    pub client_secret: String,
}

/// Consumed OAuth state payload after validating the callback `state` query parameter.
#[derive(Debug, Clone)]
pub struct OAuthStateRecord {
    pub company_id: String,
    pub user_id: String,
    pub provider: String,
    pub redirect_uri: String,
    pub code_verifier: Option<String>,
}

/// Selectable external OAuth resource (e.g., GA4 property, GSC site, Facebook Page).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OAuthResourceView {
    pub id: String,
    pub resource_type: String,
    pub resource_id: String,
    pub label: String,
    pub metadata: Option<Value>,
    pub selected: bool,
}

/// Repository managing `oauth_apps`, `oauth_states`, and `integration_oauth_resources`.
#[derive(Clone)]
pub struct OAuthRepo {
    db: Database,
    secrets: SecretBox,
}

impl OAuthRepo {
    /// Creates a new `OAuthRepo`.
    pub fn new(db: Database, secrets: SecretBox) -> Self {
        Self { db, secrets }
    }

    /// Encrypts and upserts an OAuth application's `client_id` and `client_secret`.
    pub fn upsert_app(
        &self,
        company_id: &str,
        provider: &str,
        name: Option<&str>,
        client_id: &str,
        client_secret: &str,
    ) -> AppResult<()> {
        let cid_enc = self.secrets.encrypt(client_id)?;
        let sec_enc = self.secrets.encrypt(client_secret)?;
        let now = now_iso();
        self.db.with_conn(|conn| {
            conn.execute(
                "INSERT INTO oauth_apps
                   (id, company_id, provider, name, client_id_enc, client_id_iv,
                    client_secret_enc, client_secret_iv, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?9)
                 ON CONFLICT (company_id, provider) DO UPDATE SET
                   name = excluded.name,
                   client_id_enc = excluded.client_id_enc,
                   client_id_iv = excluded.client_id_iv,
                   client_secret_enc = excluded.client_secret_enc,
                   client_secret_iv = excluded.client_secret_iv,
                   updated_at = excluded.updated_at",
                params![
                    new_id(),
                    company_id,
                    provider,
                    name,
                    cid_enc.enc,
                    cid_enc.iv,
                    sec_enc.enc,
                    sec_enc.iv,
                    now
                ],
            )
            .map_err(map_sqlite_err)?;
            Ok(())
        })
    }

    /// Loads and decrypts OAuth app credentials for `(company_id, provider)`.
    pub fn find_app(
        &self,
        company_id: &str,
        provider: &str,
    ) -> AppResult<Option<OAuthAppCredentials>> {
        let row = self.db.with_conn(|conn| {
            conn.query_row(
                "SELECT id, company_id, provider, name, client_id_enc, client_id_iv,
                        client_secret_enc, client_secret_iv
                   FROM oauth_apps WHERE company_id = ?1 AND provider = ?2",
                params![company_id, provider],
                |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, Option<String>>(3)?,
                        r.get::<_, String>(4)?,
                        r.get::<_, String>(5)?,
                        r.get::<_, String>(6)?,
                        r.get::<_, String>(7)?,
                    ))
                },
            )
            .optional()
            .map_err(map_sqlite_err)
        })?;
        let Some((id, cid, prov, name, cid_e, cid_i, sec_e, sec_i)) = row else {
            return Ok(None);
        };
        Ok(Some(OAuthAppCredentials {
            id,
            company_id: cid,
            provider: prov,
            name,
            client_id: self.secrets.decrypt(&cid_e, &cid_i)?,
            client_secret: self.secrets.decrypt(&sec_e, &sec_i)?,
        }))
    }

    /// Stores a short-lived hashed OAuth state row (10 minute TTL).
    pub fn create_state(
        &self,
        raw_state: &str,
        company_id: &str,
        user_id: &str,
        provider: &str,
        redirect_uri: &str,
        code_verifier: Option<&str>,
    ) -> AppResult<()> {
        let state_hash = sha256_hex(raw_state);
        let now = Utc::now();
        let now_s = now.to_rfc3339_opts(SecondsFormat::Millis, true);
        let expires = (now + Duration::minutes(10)).to_rfc3339_opts(SecondsFormat::Millis, true);
        let verifier_enc = match code_verifier {
            Some(v) => Some(self.secrets.encrypt(v)?),
            None => None,
        };
        self.db.with_conn(|conn| {
            let _ = conn.execute("DELETE FROM oauth_states WHERE expires_at <= ?1", [&now_s]);
            conn.execute(
                "INSERT INTO oauth_states
                   (state_hash, company_id, user_id, provider, redirect_uri,
                    code_verifier_enc, code_verifier_iv, expires_at, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                params![
                    state_hash,
                    company_id,
                    user_id,
                    provider,
                    redirect_uri,
                    verifier_enc.as_ref().map(|e| e.enc.as_str()),
                    verifier_enc.as_ref().map(|e| e.iv.as_str()),
                    expires,
                    now_s
                ],
            )
            .map_err(map_sqlite_err)?;
            Ok(())
        })
    }

    /// Consumes a single-use OAuth state token if present and unexpired.
    pub fn consume_state(&self, raw_state: &str) -> AppResult<Option<OAuthStateRecord>> {
        let state_hash = sha256_hex(raw_state);
        let now = now_iso();
        let row = self.db.transaction(|conn| {
            let found = conn
                .query_row(
                    "SELECT company_id, user_id, provider, redirect_uri,
                            code_verifier_enc, code_verifier_iv, expires_at
                       FROM oauth_states WHERE state_hash = ?1",
                    [state_hash.as_str()],
                    |r| {
                        Ok((
                            r.get::<_, String>(0)?,
                            r.get::<_, String>(1)?,
                            r.get::<_, String>(2)?,
                            r.get::<_, String>(3)?,
                            r.get::<_, Option<String>>(4)?,
                            r.get::<_, Option<String>>(5)?,
                            r.get::<_, String>(6)?,
                        ))
                    },
                )
                .optional()
                .map_err(map_sqlite_err)?;
            conn.execute(
                "DELETE FROM oauth_states WHERE state_hash = ?1",
                [state_hash.as_str()],
            )
            .map_err(map_sqlite_err)?;
            Ok(found)
        })?;
        let Some((company_id, user_id, provider, redirect_uri, ve, vi, expires_at)) = row else {
            return Ok(None);
        };
        if expires_at <= now {
            return Ok(None);
        }
        let code_verifier = match (ve, vi) {
            (Some(e), Some(i)) => Some(self.secrets.decrypt(&e, &i)?),
            _ => None,
        };
        Ok(Some(OAuthStateRecord {
            company_id,
            user_id,
            provider,
            redirect_uri,
            code_verifier,
        }))
    }

    /// Lists discovered OAuth resources for an integration.
    pub fn list_resources(&self, integration_id: &str) -> AppResult<Vec<OAuthResourceView>> {
        self.db.with_conn(|conn| {
            let mut stmt = conn
                .prepare(
                    "SELECT id, resource_type, resource_id, label, metadata_json, selected
                       FROM integration_oauth_resources
                      WHERE integration_id = ?1 ORDER BY label ASC",
                )
                .map_err(map_sqlite_err)?;
            let rows = stmt
                .query_map([integration_id], |r| {
                    let meta_raw: Option<String> = r.get(4)?;
                    let metadata = meta_raw.and_then(|s| serde_json::from_str(&s).ok());
                    Ok(OAuthResourceView {
                        id: r.get(0)?,
                        resource_type: r.get(1)?,
                        resource_id: r.get(2)?,
                        label: r.get(3)?,
                        metadata,
                        selected: r.get::<_, i64>(5)? == 1,
                    })
                })
                .map_err(map_sqlite_err)?
                .collect::<Result<Vec<_>, _>>()
                .map_err(map_sqlite_err)?;
            Ok(rows)
        })
    }

    /// Replaces selectable OAuth resources for an integration.
    pub fn replace_resources(
        &self,
        integration_id: &str,
        items: &[(String, String, String, Option<Value>, bool)],
    ) -> AppResult<()> {
        let now = now_iso();
        self.db.transaction(|conn| {
            conn.execute(
                "DELETE FROM integration_oauth_resources WHERE integration_id = ?1",
                [integration_id],
            )
            .map_err(map_sqlite_err)?;
            for (rtype, rid, label, meta, selected) in items {
                let meta_json = meta.as_ref().map(|v| v.to_string());
                conn.execute(
                    "INSERT INTO integration_oauth_resources
                       (id, integration_id, resource_type, resource_id, label, metadata_json, selected, created_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                    params![
                        new_id(),
                        integration_id,
                        rtype,
                        rid,
                        label,
                        meta_json,
                        if *selected { 1 } else { 0 },
                        now
                    ],
                )
                .map_err(map_sqlite_err)?;
            }
            Ok(())
        })
    }
}
