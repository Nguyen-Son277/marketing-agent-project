//! Model Context Protocol (MCP) server registry, inbound API key verification,
//! and OAuth state repository.

use chrono::{Duration, SecondsFormat, Utc};
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use ma_core::{new_id, now_iso, random_token, sha256_hex, AppError, AppResult};

use crate::crypto::{safe_equal, SecretBox};
use crate::database::{map_sqlite_err, Database};

/// Tuple returned when consuming an MCP OAuth PKCE state token:
/// `(company_id, server_id, user_id, code_verifier, redirect_uri)`.
pub type ConsumedMcpOauthState = (String, String, String, String, String);

/// Sanitized MCP server configuration returned to API clients.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpServerView {
    pub id: String,
    pub company_id: String,
    pub name: String,
    pub transport: String,
    pub endpoint: Option<String>,
    pub command: Option<String>,
    pub args: Vec<String>,
    pub auth_type: String,
    pub enabled: bool,
    pub status: String,
    pub capabilities: Value,
    pub last_check_at: Option<String>,
    pub last_error: Option<String>,
    pub actor_user_id: Option<String>,
    pub has_inbound_key: bool,
    pub created_at: String,
    pub updated_at: String,
}

/// Input payload for creating an MCP server entry.
#[derive(Debug, Clone)]
pub struct CreateMcpServerInput {
    pub company_id: String,
    pub name: String,
    pub transport: String,
    pub endpoint: Option<String>,
    pub command: Option<String>,
    pub args: Vec<String>,
    pub auth_type: String,
    pub auth_config: Option<Value>,
    pub env: Option<Value>,
    pub enabled: bool,
    pub actor_user_id: Option<String>,
}

/// Repository managing `mcp_servers` and `mcp_oauth_states`.
#[derive(Clone)]
pub struct McpRepo {
    db: Database,
    secrets: SecretBox,
}

impl McpRepo {
    /// Creates a new `McpRepo`.
    pub fn new(db: Database, secrets: SecretBox) -> Self {
        Self { db, secrets }
    }

    /// Creates a new MCP server configuration and returns the generated one-time inbound API key.
    pub fn create(&self, input: CreateMcpServerInput) -> AppResult<(McpServerView, String)> {
        let id = new_id();
        let now = now_iso();
        let args_json = serde_json::to_string(&input.args).unwrap_or_else(|_| "[]".to_string());
        let auth_enc = match input.auth_config {
            Some(ref v) => Some(self.secrets.encrypt_json(v)?),
            None => None,
        };
        let env_enc = match input.env {
            Some(ref v) => Some(self.secrets.encrypt_json(v)?),
            None => None,
        };
        let inbound_key = format!("mcp_{}", random_token(32));
        let inbound_enc = self.secrets.encrypt(&inbound_key)?;

        self.db.with_conn(|conn| {
            conn.execute(
                "INSERT INTO mcp_servers
                   (id, company_id, name, transport, endpoint, command, args_json, auth_type,
                    auth_config_enc, auth_config_iv, env_enc, env_iv, enabled, status,
                    inbound_key_enc, inbound_key_iv, actor_user_id, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, 'configured', ?14, ?15, ?16, ?17, ?17)",
                params![
                    id,
                    input.company_id,
                    input.name,
                    input.transport,
                    input.endpoint,
                    input.command,
                    args_json,
                    input.auth_type,
                    auth_enc.as_ref().map(|e| e.enc.as_str()),
                    auth_enc.as_ref().map(|e| e.iv.as_str()),
                    env_enc.as_ref().map(|e| e.enc.as_str()),
                    env_enc.as_ref().map(|e| e.iv.as_str()),
                    if input.enabled { 1 } else { 0 },
                    inbound_enc.enc,
                    inbound_enc.iv,
                    input.actor_user_id,
                    now
                ],
            )
            .map_err(map_sqlite_err)?;
            Ok(())
        })?;
        let view = self
            .find(&input.company_id, &id)?
            .ok_or_else(|| AppError::internal("Created MCP server not found."))?;
        Ok((view, inbound_key))
    }

    /// Lists all MCP servers configured for `company_id`.
    pub fn list(&self, company_id: &str) -> AppResult<Vec<McpServerView>> {
        self.db.with_conn(|conn| {
            let mut stmt = conn
                .prepare(
                    "SELECT id, company_id, name, transport, endpoint, command, args_json, auth_type,
                            enabled, status, capabilities_json, last_check_at, last_error,
                            actor_user_id, inbound_key_enc, created_at, updated_at
                       FROM mcp_servers WHERE company_id = ?1 ORDER BY created_at ASC",
                )
                .map_err(map_sqlite_err)?;
            let rows = stmt
                .query_map([company_id], row_to_mcp)
                .map_err(map_sqlite_err)?
                .collect::<Result<Vec<_>, _>>()
                .map_err(map_sqlite_err)?;
            Ok(rows)
        })
    }

    /// Finds an MCP server by `(company_id, server_id)`.
    pub fn find(&self, company_id: &str, server_id: &str) -> AppResult<Option<McpServerView>> {
        self.db.with_conn(|conn| {
            conn.query_row(
                "SELECT id, company_id, name, transport, endpoint, command, args_json, auth_type,
                        enabled, status, capabilities_json, last_check_at, last_error,
                        actor_user_id, inbound_key_enc, created_at, updated_at
                   FROM mcp_servers WHERE company_id = ?1 AND id = ?2",
                params![company_id, server_id],
                row_to_mcp,
            )
            .optional()
            .map_err(map_sqlite_err)
        })
    }

    /// Decrypts the auth config and environment map for an MCP server.
    pub fn decrypt_secrets(
        &self,
        company_id: &str,
        server_id: &str,
    ) -> AppResult<(Option<Value>, Option<Value>)> {
        let row = self.db.with_conn(|conn| {
            conn.query_row(
                "SELECT auth_config_enc, auth_config_iv, env_enc, env_iv
                   FROM mcp_servers WHERE company_id = ?1 AND id = ?2",
                params![company_id, server_id],
                |r| {
                    Ok((
                        r.get::<_, Option<String>>(0)?,
                        r.get::<_, Option<String>>(1)?,
                        r.get::<_, Option<String>>(2)?,
                        r.get::<_, Option<String>>(3)?,
                    ))
                },
            )
            .optional()
            .map_err(map_sqlite_err)?
            .ok_or_else(|| AppError::not_found("MCP server not found."))
        })?;
        let auth = self.secrets.decrypt_json(row.0.as_deref(), row.1.as_deref())?;
        let env = self.secrets.decrypt_json(row.2.as_deref(), row.3.as_deref())?;
        Ok((auth, env))
    }

    /// Updates MCP server mutable properties and optional encrypted secrets.
    #[allow(clippy::too_many_arguments)]
    pub fn update(
        &self,
        company_id: &str,
        server_id: &str,
        name: Option<&str>,
        endpoint: Option<Option<&str>>,
        command: Option<Option<&str>>,
        args: Option<&[String]>,
        auth_type: Option<&str>,
        auth_config: Option<&Value>,
        env: Option<&Value>,
        enabled: Option<bool>,
    ) -> AppResult<McpServerView> {
        let cur = self
            .find(company_id, server_id)?
            .ok_or_else(|| AppError::not_found("MCP server not found."))?;
        let next_name = name.unwrap_or(&cur.name);
        let next_endpoint = match endpoint {
            Some(opt) => opt.map(str::to_string),
            None => cur.endpoint,
        };
        let next_command = match command {
            Some(opt) => opt.map(str::to_string),
            None => cur.command,
        };
        let next_args = args
            .map(|a| serde_json::to_string(a).unwrap_or_else(|_| "[]".to_string()))
            .unwrap_or_else(|| serde_json::to_string(&cur.args).unwrap_or_else(|_| "[]".to_string()));
        let next_auth = auth_type.unwrap_or(&cur.auth_type);
        let next_enabled = enabled.unwrap_or(cur.enabled);
        let now = now_iso();

        self.db.with_conn(|conn| {
            conn.execute(
                "UPDATE mcp_servers
                    SET name = ?1, endpoint = ?2, command = ?3, args_json = ?4,
                        auth_type = ?5, enabled = ?6, updated_at = ?7
                  WHERE company_id = ?8 AND id = ?9",
                params![
                    next_name,
                    next_endpoint,
                    next_command,
                    next_args,
                    next_auth,
                    if next_enabled { 1 } else { 0 },
                    now,
                    company_id,
                    server_id
                ],
            )
            .map_err(map_sqlite_err)?;

            if let Some(cfg) = auth_config {
                let enc = self.secrets.encrypt_json(cfg)?;
                conn.execute(
                    "UPDATE mcp_servers SET auth_config_enc = ?1, auth_config_iv = ?2
                      WHERE company_id = ?3 AND id = ?4",
                    params![enc.enc, enc.iv, company_id, server_id],
                )
                .map_err(map_sqlite_err)?;
            }
            if let Some(e) = env {
                let enc = self.secrets.encrypt_json(e)?;
                conn.execute(
                    "UPDATE mcp_servers SET env_enc = ?1, env_iv = ?2
                      WHERE company_id = ?3 AND id = ?4",
                    params![enc.enc, enc.iv, company_id, server_id],
                )
                .map_err(map_sqlite_err)?;
            }
            Ok(())
        })?;
        self.find(company_id, server_id)?
            .ok_or_else(|| AppError::not_found("MCP server not found."))
    }

    /// Updates capability snapshot and health check status after probing an MCP server.
    pub fn update_check_status(
        &self,
        company_id: &str,
        server_id: &str,
        status: &str,
        capabilities: Option<&Value>,
        last_error: Option<&str>,
    ) -> AppResult<()> {
        let now = now_iso();
        let cap_json = capabilities.map(|v| v.to_string());
        self.db.with_conn(|conn| {
            conn.execute(
                "UPDATE mcp_servers
                    SET status = ?1, capabilities_json = COALESCE(?2, capabilities_json),
                        last_check_at = ?3, last_error = ?4, updated_at = ?3
                  WHERE company_id = ?5 AND id = ?6",
                params![status, cap_json, now, last_error, company_id, server_id],
            )
            .map_err(map_sqlite_err)?;
            Ok(())
        })
    }

    /// Deletes an MCP server.
    pub fn delete(&self, company_id: &str, server_id: &str) -> AppResult<()> {
        self.db.with_conn(|conn| {
            let changed = conn
                .execute(
                    "DELETE FROM mcp_servers WHERE company_id = ?1 AND id = ?2",
                    params![company_id, server_id],
                )
                .map_err(map_sqlite_err)?;
            if changed == 0 {
                return Err(AppError::not_found("MCP server not found."));
            }
            Ok(())
        })
    }

    /// Authenticates an inbound `/mcp/:companyId` bearer/API key and returns the matching `actor_user_id`.
    pub fn verify_inbound_key(
        &self,
        company_id: &str,
        presented_key: &str,
    ) -> AppResult<Option<String>> {
        let rows = self.db.with_conn(|conn| {
            let mut stmt = conn
                .prepare(
                    "SELECT inbound_key_enc, inbound_key_iv, actor_user_id
                       FROM mcp_servers
                      WHERE company_id = ?1 AND enabled = 1 AND inbound_key_enc IS NOT NULL",
                )
                .map_err(map_sqlite_err)?;
            let mapped = stmt
                .query_map([company_id], |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, Option<String>>(2)?,
                    ))
                })
                .map_err(map_sqlite_err)?
                .collect::<Result<Vec<_>, _>>()
                .map_err(map_sqlite_err)?;
            Ok(mapped)
        })?;
        for (enc, iv, actor) in rows {
            if let Ok(decrypted) = self.secrets.decrypt(&enc, &iv) {
                if safe_equal(&decrypted, presented_key) {
                    return Ok(actor);
                }
            }
        }
        Ok(None)
    }

    /// Stores a short-lived MCP OAuth PKCE state row.
    pub fn create_oauth_state(
        &self,
        raw_state: &str,
        company_id: &str,
        server_id: &str,
        user_id: &str,
        verifier: &str,
        redirect_uri: &str,
    ) -> AppResult<()> {
        let hash = sha256_hex(raw_state);
        let enc = self.secrets.encrypt(verifier)?;
        let now = Utc::now();
        let now_s = now.to_rfc3339_opts(SecondsFormat::Millis, true);
        let expires = (now + Duration::minutes(10)).to_rfc3339_opts(SecondsFormat::Millis, true);
        self.db.with_conn(|conn| {
            conn.execute(
                "INSERT INTO mcp_oauth_states
                   (state_hash, company_id, server_id, user_id, verifier_enc, verifier_iv, redirect_uri, expires_at, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                params![hash, company_id, server_id, user_id, enc.enc, enc.iv, redirect_uri, expires, now_s],
            )
            .map_err(map_sqlite_err)?;
            Ok(())
        })
    }

    /// Consumes an MCP OAuth state row, returning `(company_id, server_id, user_id, verifier, redirect_uri)`.
    pub fn consume_oauth_state(
        &self,
        raw_state: &str,
    ) -> AppResult<Option<ConsumedMcpOauthState>> {
        let hash = sha256_hex(raw_state);
        let now = now_iso();
        let row = self.db.transaction(|conn| {
            let found = conn
                .query_row(
                    "SELECT company_id, server_id, user_id, verifier_enc, verifier_iv, redirect_uri, expires_at
                       FROM mcp_oauth_states WHERE state_hash = ?1",
                    [hash.as_str()],
                    |r| {
                        Ok((
                            r.get::<_, String>(0)?,
                            r.get::<_, String>(1)?,
                            r.get::<_, String>(2)?,
                            r.get::<_, String>(3)?,
                            r.get::<_, String>(4)?,
                            r.get::<_, String>(5)?,
                            r.get::<_, String>(6)?,
                        ))
                    },
                )
                .optional()
                .map_err(map_sqlite_err)?;
            conn.execute("DELETE FROM mcp_oauth_states WHERE state_hash = ?1", [hash.as_str()])
                .map_err(map_sqlite_err)?;
            Ok(found)
        })?;
        let Some((cid, sid, uid, ve, vi, uri, exp)) = row else {
            return Ok(None);
        };
        if exp <= now {
            return Ok(None);
        }
        let verifier = self.secrets.decrypt(&ve, &vi)?;
        Ok(Some((cid, sid, uid, verifier, uri)))
    }
}

fn row_to_mcp(r: &rusqlite::Row<'_>) -> rusqlite::Result<McpServerView> {
    let args_json: String = r.get(6)?;
    let cap_json: String = r.get(10)?;
    let inbound_enc: Option<String> = r.get(14)?;
    Ok(McpServerView {
        id: r.get(0)?,
        company_id: r.get(1)?,
        name: r.get(2)?,
        transport: r.get(3)?,
        endpoint: r.get(4)?,
        command: r.get(5)?,
        args: serde_json::from_str(&args_json).unwrap_or_default(),
        auth_type: r.get(7)?,
        enabled: r.get::<_, i64>(8)? == 1,
        status: r.get(9)?,
        capabilities: serde_json::from_str(&cap_json)
            .unwrap_or_else(|_| serde_json::json!({"tools":[],"resources":[],"prompts":[]})),
        last_check_at: r.get(11)?,
        last_error: r.get(12)?,
        actor_user_id: r.get(13)?,
        has_inbound_key: inbound_enc.is_some(),
        created_at: r.get(15)?,
        updated_at: r.get(16)?,
    })
}
