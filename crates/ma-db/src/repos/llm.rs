//! LLM providers, encrypted API keys, round-robin key rotation, models, routes, and fallbacks.

use std::collections::HashSet;

use rusqlite::{params, OptionalExtension};
use serde_json::Value;

use ma_core::{new_id, now_iso, AppError, AppResult};

use crate::crypto::{key_hint, SecretBox};
use crate::database::{map_sqlite_err, Database};
use crate::models::{
    LlmModelRecord, LlmProviderKeyRecord, LlmProviderRecord, ModelFallbackRecord, ModelRouteRecord,
    ResolvedProviderKey,
};

/// Maximum calls per API key block in `round_robin` mode before rotating to the next key.
pub const ROUND_ROBIN_BLOCK_SIZE: i64 = 3;

/// Input for creating an LLM provider record.
#[derive(Debug, Clone)]
pub struct CreateProviderInput {
    pub company_id: Option<String>,
    pub name: String,
    pub kind: String,
    pub base_url: String,
    pub key_usage_mode: Option<String>,
    pub extra: Option<Value>,
    pub enabled: Option<bool>,
}

/// Patch for updating an existing LLM provider.
#[derive(Debug, Clone, Default)]
pub struct UpdateProviderPatch {
    pub name: Option<String>,
    pub kind: Option<String>,
    pub base_url: Option<String>,
    pub key_usage_mode: Option<String>,
    pub extra: Option<Value>,
    pub enabled: Option<bool>,
}

/// Input for creating an LLM model record.
#[derive(Debug, Clone)]
pub struct CreateModelInput {
    pub provider_id: String,
    pub model_id: String,
    pub label: String,
    pub context_window: i64,
    pub max_output: i64,
    pub supports_tools: bool,
    pub supports_vision: bool,
    pub cost_in_per_mtok: f64,
    pub cost_out_per_mtok: f64,
    pub enabled: bool,
}

/// Patch for updating an LLM model.
#[derive(Debug, Clone, Default)]
pub struct UpdateModelPatch {
    pub label: Option<String>,
    pub context_window: Option<i64>,
    pub max_output: Option<i64>,
    pub supports_tools: Option<bool>,
    pub supports_vision: Option<bool>,
    pub cost_in_per_mtok: Option<f64>,
    pub cost_out_per_mtok: Option<f64>,
    pub enabled: Option<bool>,
}

/// Repository managing `llm_providers`, `llm_provider_keys`, `llm_provider_key_rotation`,
/// `llm_models`, `model_routes`, and `agent_model_fallbacks`.
#[derive(Clone)]
pub struct LlmRepo {
    db: Database,
    secrets: SecretBox,
}

impl LlmRepo {
    /// Creates a new `LlmRepo`.
    pub fn new(db: Database, secrets: SecretBox) -> Self {
        Self { db, secrets }
    }

    /* ----------------------------------------------------------- providers */

    /// Creates a new LLM provider endpoint.
    pub fn create_provider(&self, input: CreateProviderInput) -> AppResult<LlmProviderRecord> {
        let id = new_id();
        let now = now_iso();
        let base_url = input.base_url.trim_end_matches('/').to_string();
        let mode = input
            .key_usage_mode
            .unwrap_or_else(|| "failover".to_string());
        let extra_json = input.extra.map(|v| v.to_string());
        let enabled = if input.enabled.unwrap_or(true) { 1 } else { 0 };

        self.db.with_conn(|conn| {
            conn.execute(
                "INSERT INTO llm_providers (id, company_id, name, kind, base_url, key_usage_mode, extra_json, enabled, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                params![id, input.company_id, input.name, input.kind, base_url, mode, extra_json, enabled, now],
            )
            .map_err(map_sqlite_err)?;
            Ok(())
        })?;
        self.require_provider(&id)
    }

    /// Updates a provider's metadata and resets round-robin rotation when `key_usage_mode` changes.
    pub fn update_provider(
        &self,
        id: &str,
        patch: UpdateProviderPatch,
    ) -> AppResult<LlmProviderRecord> {
        let current = self.require_provider(id)?;
        let name = patch.name.unwrap_or(current.name);
        let kind = patch.kind.unwrap_or(current.kind);
        let base_url = patch
            .base_url
            .map(|u| u.trim_end_matches('/').to_string())
            .unwrap_or(current.base_url);
        let mode_changed = patch
            .key_usage_mode
            .as_deref()
            .map(|m| m != current.key_usage_mode)
            .unwrap_or(false);
        let key_usage_mode = patch.key_usage_mode.unwrap_or(current.key_usage_mode);
        let extra_json = match patch.extra {
            Some(v) => Some(v.to_string()),
            None => current.extra_json,
        };
        let enabled = patch.enabled.unwrap_or(current.enabled);

        self.db.transaction(|conn| {
            conn.execute(
                "UPDATE llm_providers
                    SET name = ?1, kind = ?2, base_url = ?3, key_usage_mode = ?4,
                        extra_json = ?5, enabled = ?6
                  WHERE id = ?7",
                params![
                    name,
                    kind,
                    base_url,
                    key_usage_mode,
                    extra_json,
                    if enabled { 1 } else { 0 },
                    id
                ],
            )
            .map_err(map_sqlite_err)?;
            if mode_changed {
                conn.execute(
                    "DELETE FROM llm_provider_key_rotation WHERE provider_id = ?1",
                    [id],
                )
                .map_err(map_sqlite_err)?;
            }
            Ok(())
        })?;
        self.require_provider(id)
    }

    /// Deletes a provider and cascades to its keys and models.
    pub fn delete_provider(&self, id: &str) -> AppResult<()> {
        self.db.with_conn(|conn| {
            conn.execute("DELETE FROM llm_providers WHERE id = ?1", [id])
                .map_err(map_sqlite_err)?;
            Ok(())
        })
    }

    /// Looks up a provider by ID.
    pub fn find_provider(&self, id: &str) -> AppResult<Option<LlmProviderRecord>> {
        self.db.with_conn(|conn| {
            conn.query_row(
                "SELECT id, company_id, name, kind, base_url, key_usage_mode, extra_json, enabled, created_at
                   FROM llm_providers WHERE id = ?1",
                [id],
                row_to_provider,
            )
            .optional()
            .map_err(map_sqlite_err)
        })
    }

    /// Loads a provider or returns 404.
    pub fn require_provider(&self, id: &str) -> AppResult<LlmProviderRecord> {
        self.find_provider(id)?
            .ok_or_else(|| AppError::not_found("LLM provider not found."))
    }

    /// Lists providers visible to `company_id` (global + company-owned).
    pub fn list_providers(
        &self,
        company_id: &str,
        include_disabled: bool,
    ) -> AppResult<Vec<LlmProviderRecord>> {
        let sql = if include_disabled {
            "SELECT id, company_id, name, kind, base_url, key_usage_mode, extra_json, enabled, created_at
               FROM llm_providers
              WHERE company_id IS NULL OR company_id = ?1
              ORDER BY (company_id IS NULL) DESC, name ASC"
        } else {
            "SELECT id, company_id, name, kind, base_url, key_usage_mode, extra_json, enabled, created_at
               FROM llm_providers
              WHERE (company_id IS NULL OR company_id = ?1) AND enabled = 1
              ORDER BY (company_id IS NULL) DESC, name ASC"
        };
        self.db.with_conn(|conn| {
            let mut stmt = conn.prepare(sql).map_err(map_sqlite_err)?;
            let rows = stmt
                .query_map([company_id], row_to_provider)
                .map_err(map_sqlite_err)?;
            let mut out = Vec::new();
            for r in rows {
                out.push(r.map_err(map_sqlite_err)?);
            }
            Ok(out)
        })
    }

    /* ------------------------------------------------------- provider keys */

    /// Encrypts and inserts a new API key for `provider_id`, resetting rotation state.
    pub fn create_provider_key(
        &self,
        provider_id: &str,
        label: &str,
        api_key: &str,
        priority: i64,
        enabled: bool,
    ) -> AppResult<LlmProviderKeyRecord> {
        let id = new_id();
        let encrypted = self.secrets.encrypt(api_key)?;
        let hint = key_hint(api_key);
        let now = now_iso();
        self.db.transaction(|conn| {
            conn.execute(
                "INSERT INTO llm_provider_keys
                   (id, provider_id, label, api_key_enc, api_key_iv, api_key_hint, priority, enabled, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                params![
                    id,
                    provider_id,
                    label,
                    encrypted.enc,
                    encrypted.iv,
                    hint,
                    priority,
                    if enabled { 1 } else { 0 },
                    now
                ],
            )
            .map_err(map_sqlite_err)?;
            conn.execute(
                "DELETE FROM llm_provider_key_rotation WHERE provider_id = ?1",
                [provider_id],
            )
            .map_err(map_sqlite_err)?;
            Ok(())
        })?;
        self.require_provider_key(&id)
    }

    /// Updates a provider API key's metadata or re-encrypts a replacement key.
    pub fn update_provider_key(
        &self,
        id: &str,
        label: Option<String>,
        api_key: Option<String>,
        priority: Option<i64>,
        enabled: Option<bool>,
    ) -> AppResult<LlmProviderKeyRecord> {
        let current = self.require_provider_key(id)?;
        let next_label = label.unwrap_or(current.label);
        let next_priority = priority.unwrap_or(current.priority);
        let next_enabled = enabled.unwrap_or(current.enabled);

        self.db.transaction(|conn| {
            if let Some(raw_key) = api_key {
                let encrypted = self.secrets.encrypt(&raw_key)?;
                let hint = key_hint(&raw_key);
                conn.execute(
                    "UPDATE llm_provider_keys
                        SET label = ?1, api_key_enc = ?2, api_key_iv = ?3, api_key_hint = ?4,
                            priority = ?5, enabled = ?6
                      WHERE id = ?7",
                    params![
                        next_label,
                        encrypted.enc,
                        encrypted.iv,
                        hint,
                        next_priority,
                        if next_enabled { 1 } else { 0 },
                        id
                    ],
                )
                .map_err(map_sqlite_err)?;
            } else {
                conn.execute(
                    "UPDATE llm_provider_keys SET label = ?1, priority = ?2, enabled = ?3 WHERE id = ?4",
                    params![next_label, next_priority, if next_enabled { 1 } else { 0 }, id],
                )
                .map_err(map_sqlite_err)?;
            }
            conn.execute(
                "DELETE FROM llm_provider_key_rotation WHERE provider_id = ?1",
                [current.provider_id.as_str()],
            )
            .map_err(map_sqlite_err)?;
            Ok(())
        })?;
        self.require_provider_key(id)
    }

    /// Deletes a provider API key and resets rotation state.
    pub fn delete_provider_key(&self, id: &str) -> AppResult<()> {
        let key = self.require_provider_key(id)?;
        self.db.transaction(|conn| {
            conn.execute("DELETE FROM llm_provider_keys WHERE id = ?1", [id])
                .map_err(map_sqlite_err)?;
            conn.execute(
                "DELETE FROM llm_provider_key_rotation WHERE provider_id = ?1",
                [key.provider_id.as_str()],
            )
            .map_err(map_sqlite_err)?;
            Ok(())
        })
    }

    /// Finds a provider key by ID.
    pub fn find_provider_key(&self, id: &str) -> AppResult<Option<LlmProviderKeyRecord>> {
        self.db.with_conn(|conn| {
            conn.query_row(
                "SELECT id, provider_id, label, api_key_hint, priority, enabled, created_at
                   FROM llm_provider_keys WHERE id = ?1",
                [id],
                row_to_provider_key,
            )
            .optional()
            .map_err(map_sqlite_err)
        })
    }

    /// Loads a provider key or returns 404.
    pub fn require_provider_key(&self, id: &str) -> AppResult<LlmProviderKeyRecord> {
        self.find_provider_key(id)?
            .ok_or_else(|| AppError::not_found("API key not found."))
    }

    /// Lists provider keys ordered by ascending priority and creation order.
    pub fn list_provider_keys(
        &self,
        provider_id: &str,
        include_disabled: bool,
    ) -> AppResult<Vec<LlmProviderKeyRecord>> {
        let sql = if include_disabled {
            "SELECT id, provider_id, label, api_key_hint, priority, enabled, created_at
               FROM llm_provider_keys WHERE provider_id = ?1
              ORDER BY priority ASC, created_at ASC, id ASC"
        } else {
            "SELECT id, provider_id, label, api_key_hint, priority, enabled, created_at
               FROM llm_provider_keys WHERE provider_id = ?1 AND enabled = 1
              ORDER BY priority ASC, created_at ASC, id ASC"
        };
        self.db.with_conn(|conn| {
            let mut stmt = conn.prepare(sql).map_err(map_sqlite_err)?;
            let rows = stmt
                .query_map([provider_id], row_to_provider_key)
                .map_err(map_sqlite_err)?;
            let mut out = Vec::new();
            for r in rows {
                out.push(r.map_err(map_sqlite_err)?);
            }
            Ok(out)
        })
    }

    /// Decrypts a single API key by ID for provider/key connectivity probes.
    pub fn decrypt_provider_key(&self, key_id: &str) -> AppResult<ResolvedProviderKey> {
        let (id, label, enc, iv) = self.db.with_conn(|conn| {
            conn.query_row(
                "SELECT id, label, api_key_enc, api_key_iv FROM llm_provider_keys WHERE id = ?1",
                [key_id],
                |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, Option<String>>(2)?,
                        r.get::<_, Option<String>>(3)?,
                    ))
                },
            )
            .optional()
            .map_err(map_sqlite_err)?
            .ok_or_else(|| AppError::not_found("API key not found."))
        })?;
        let api_key = match (enc, iv) {
            (Some(e), Some(i)) => self.secrets.decrypt(&e, &i)?,
            _ => String::new(),
        };
        Ok(ResolvedProviderKey {
            id,
            label,
            api_key,
            block_id: None,
        })
    }

    /// Resolves all enabled decrypted keys for a provider in priority order.
    pub fn resolve_provider_keys(
        &self,
        provider_id: &str,
    ) -> AppResult<Vec<ResolvedProviderKey>> {
        let rows = self.db.with_conn(|conn| {
            let mut stmt = conn
                .prepare(
                    "SELECT id, label, api_key_enc, api_key_iv
                       FROM llm_provider_keys
                      WHERE provider_id = ?1 AND enabled = 1
                      ORDER BY priority ASC, created_at ASC, id ASC",
                )
                .map_err(map_sqlite_err)?;
            let mapped = stmt
                .query_map([provider_id], |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, Option<String>>(2)?,
                        r.get::<_, Option<String>>(3)?,
                    ))
                })
                .map_err(map_sqlite_err)?;
            let mut out = Vec::new();
            for r in mapped {
                out.push(r.map_err(map_sqlite_err)?);
            }
            Ok(out)
        })?;

        let mut decrypted = Vec::with_capacity(rows.len());
        for (id, label, enc, iv) in rows {
            let api_key = match (enc, iv) {
                (Some(e), Some(i)) => self.secrets.decrypt(&e, &i)?,
                _ => String::new(),
            };
            decrypted.push(ResolvedProviderKey {
                id,
                label,
                api_key,
                block_id: None,
            });
        }
        Ok(decrypted)
    }

    /// Atomically selects the next API key for a provider honoring `failover` vs `round_robin`
    /// (blocks of 3 requests per key) and excluding any `excluded_key_ids` that already failed.
    pub fn select_provider_key(
        &self,
        provider: &LlmProviderRecord,
        excluded_key_ids: &[String],
    ) -> AppResult<Option<ResolvedProviderKey>> {
        let all_keys = self.resolve_provider_keys(&provider.id)?;
        let excluded: HashSet<&str> = excluded_key_ids.iter().map(String::as_str).collect();
        let candidates: Vec<ResolvedProviderKey> = all_keys
            .into_iter()
            .filter(|k| !excluded.contains(k.id.as_str()))
            .collect();
        if candidates.is_empty() {
            return Ok(None);
        }
        if provider.key_usage_mode != "round_robin" {
            return Ok(Some(candidates.into_iter().next().unwrap()));
        }

        // Atomic 3-call block allocation inside SQLite IMMEDIATE transaction.
        let (chosen_idx, block_id) = self.db.transaction(|conn| {
            let state: Option<(Option<String>, i64, String)> = conn
                .query_row(
                    "SELECT key_id, calls_used, block_id FROM llm_provider_key_rotation WHERE provider_id = ?1",
                    [provider.id.as_str()],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .optional()
                .map_err(map_sqlite_err)?;

            let (next_idx, next_calls, next_block_id) = match state {
                Some((Some(cur_key_id), calls_used, cur_block)) => {
                    if let Some(pos) = candidates.iter().position(|c| c.id == cur_key_id) {
                        if calls_used < ROUND_ROBIN_BLOCK_SIZE {
                            (pos, calls_used + 1, cur_block)
                        } else {
                            ((pos + 1) % candidates.len(), 1, new_id())
                        }
                    } else {
                        (0, 1, new_id())
                    }
                }
                _ => (0, 1, new_id()),
            };

            let chosen_key_id = &candidates[next_idx].id;
            conn.execute(
                "INSERT INTO llm_provider_key_rotation (provider_id, key_id, calls_used, block_id)
                 VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT (provider_id) DO UPDATE SET
                   key_id = excluded.key_id,
                   calls_used = excluded.calls_used,
                   block_id = excluded.block_id",
                params![provider.id, chosen_key_id, next_calls, next_block_id],
            )
            .map_err(map_sqlite_err)?;
            Ok((next_idx, next_block_id))
        })?;

        let mut chosen = candidates.into_iter().nth(chosen_idx).unwrap();
        chosen.block_id = Some(block_id);
        Ok(Some(chosen))
    }

    /// Marks the active round-robin block as exhausted when `key_id` fails so the next
    /// request immediately rotates to the subsequent key.
    pub fn skip_failed_provider_key(
        &self,
        provider_id: &str,
        key_id: &str,
        block_id: &str,
    ) -> AppResult<()> {
        self.db.with_conn(|conn| {
            conn.execute(
                "UPDATE llm_provider_key_rotation
                    SET calls_used = ?1
                  WHERE provider_id = ?2 AND key_id = ?3 AND block_id = ?4",
                params![ROUND_ROBIN_BLOCK_SIZE, provider_id, key_id, block_id],
            )
            .map_err(map_sqlite_err)?;
            Ok(())
        })
    }

    /* -------------------------------------------------------------- models */

    /// Creates a new LLM model entry.
    pub fn create_model(&self, input: CreateModelInput) -> AppResult<LlmModelRecord> {
        let id = new_id();
        let now = now_iso();
        self.db.with_conn(|conn| {
            conn.execute(
                "INSERT INTO llm_models
                   (id, provider_id, model_id, label, context_window, max_output,
                    supports_tools, supports_vision, cost_in_per_mtok, cost_out_per_mtok, enabled, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
                params![
                    id,
                    input.provider_id,
                    input.model_id,
                    input.label,
                    input.context_window,
                    input.max_output,
                    if input.supports_tools { 1 } else { 0 },
                    if input.supports_vision { 1 } else { 0 },
                    input.cost_in_per_mtok,
                    input.cost_out_per_mtok,
                    if input.enabled { 1 } else { 0 },
                    now
                ],
            )
            .map_err(map_sqlite_err)?;
            Ok(())
        })?;
        self.find_model(&id)?
            .ok_or_else(|| AppError::internal("Created model not found."))
    }

    /// Updates a model's mutable metadata and pricing.
    pub fn update_model(&self, id: &str, patch: UpdateModelPatch) -> AppResult<LlmModelRecord> {
        let current = self
            .find_model(id)?
            .ok_or_else(|| AppError::not_found("Model not found."))?;
        let label = patch.label.unwrap_or(current.label);
        let context_window = patch.context_window.unwrap_or(current.context_window);
        let max_output = patch.max_output.unwrap_or(current.max_output);
        let supports_tools = patch.supports_tools.unwrap_or(current.supports_tools);
        let supports_vision = patch.supports_vision.unwrap_or(current.supports_vision);
        let cost_in = patch.cost_in_per_mtok.unwrap_or(current.cost_in_per_mtok);
        let cost_out = patch.cost_out_per_mtok.unwrap_or(current.cost_out_per_mtok);
        let enabled = patch.enabled.unwrap_or(current.enabled);

        self.db.with_conn(|conn| {
            conn.execute(
                "UPDATE llm_models
                    SET label = ?1, context_window = ?2, max_output = ?3,
                        supports_tools = ?4, supports_vision = ?5,
                        cost_in_per_mtok = ?6, cost_out_per_mtok = ?7, enabled = ?8
                  WHERE id = ?9",
                params![
                    label,
                    context_window,
                    max_output,
                    if supports_tools { 1 } else { 0 },
                    if supports_vision { 1 } else { 0 },
                    cost_in,
                    cost_out,
                    if enabled { 1 } else { 0 },
                    id
                ],
            )
            .map_err(map_sqlite_err)?;
            Ok(())
        })?;
        self.find_model(id)?
            .ok_or_else(|| AppError::not_found("Model not found."))
    }

    /// Deletes a model, rejecting deletion with `409 Conflict` if referenced by any preset, route, or fallback.
    pub fn delete_model(&self, id: &str) -> AppResult<()> {
        if self.count_model_references(id)? > 0 {
            return Err(AppError::conflict(
                "Cannot delete a model currently assigned to an agent, route, or fallback.",
            ));
        }
        self.db.with_conn(|conn| {
            conn.execute("DELETE FROM llm_models WHERE id = ?1", [id])
                .map_err(map_sqlite_err)?;
            Ok(())
        })
    }

    /// Purges all unreferenced models belonging to `provider_id`, returning the count removed.
    pub fn purge_unused_models(&self, provider_id: &str) -> AppResult<usize> {
        self.db.with_conn(|conn| {
            let deleted = conn
                .execute(
                    "DELETE FROM llm_models
                      WHERE provider_id = ?1
                        AND id NOT IN (SELECT model_fk FROM agent_presets WHERE model_fk IS NOT NULL)
                        AND id NOT IN (SELECT model_fk FROM model_routes)
                        AND id NOT IN (SELECT model_fk FROM agent_model_fallbacks)",
                    [provider_id],
                )
                .map_err(map_sqlite_err)?;
            Ok(deleted)
        })
    }

    /// Counts how many agent presets, routes, and fallbacks reference `model_fk`.
    pub fn count_model_references(&self, model_fk: &str) -> AppResult<i64> {
        self.db.with_conn(|conn| {
            let n: i64 = conn
                .query_row(
                    "SELECT
                       (SELECT COUNT(*) FROM agent_presets WHERE model_fk = ?1) +
                       (SELECT COUNT(*) FROM model_routes WHERE model_fk = ?1) +
                       (SELECT COUNT(*) FROM agent_model_fallbacks WHERE model_fk = ?1)",
                    [model_fk],
                    |r| r.get(0),
                )
                .map_err(map_sqlite_err)?;
            Ok(n)
        })
    }

    /// Finds a model by primary key ID.
    pub fn find_model(&self, id: &str) -> AppResult<Option<LlmModelRecord>> {
        self.db.with_conn(|conn| {
            conn.query_row(
                "SELECT id, provider_id, model_id, label, context_window, max_output,
                        supports_tools, supports_vision, cost_in_per_mtok, cost_out_per_mtok, enabled
                   FROM llm_models WHERE id = ?1",
                [id],
                row_to_model,
            )
            .optional()
            .map_err(map_sqlite_err)
        })
    }

    /// Lists all models belonging to a specific provider.
    pub fn list_models_for_provider(
        &self,
        provider_id: &str,
        include_disabled: bool,
    ) -> AppResult<Vec<LlmModelRecord>> {
        let sql = if include_disabled {
            "SELECT id, provider_id, model_id, label, context_window, max_output,
                    supports_tools, supports_vision, cost_in_per_mtok, cost_out_per_mtok, enabled
               FROM llm_models WHERE provider_id = ?1 ORDER BY label ASC"
        } else {
            "SELECT id, provider_id, model_id, label, context_window, max_output,
                    supports_tools, supports_vision, cost_in_per_mtok, cost_out_per_mtok, enabled
               FROM llm_models WHERE provider_id = ?1 AND enabled = 1 ORDER BY label ASC"
        };
        self.db.with_conn(|conn| {
            let mut stmt = conn.prepare(sql).map_err(map_sqlite_err)?;
            let rows = stmt
                .query_map([provider_id], row_to_model)
                .map_err(map_sqlite_err)?;
            let mut out = Vec::new();
            for r in rows {
                out.push(r.map_err(map_sqlite_err)?);
            }
            Ok(out)
        })
    }

    /// Lists all models accessible to `company_id`.
    pub fn list_models_for_company(
        &self,
        company_id: &str,
        include_disabled: bool,
    ) -> AppResult<Vec<LlmModelRecord>> {
        let sql = if include_disabled {
            "SELECT m.id, m.provider_id, m.model_id, m.label, m.context_window, m.max_output,
                    m.supports_tools, m.supports_vision, m.cost_in_per_mtok, m.cost_out_per_mtok, m.enabled
               FROM llm_models m
               JOIN llm_providers p ON p.id = m.provider_id
              WHERE p.company_id IS NULL OR p.company_id = ?1
              ORDER BY p.name ASC, m.label ASC"
        } else {
            "SELECT m.id, m.provider_id, m.model_id, m.label, m.context_window, m.max_output,
                    m.supports_tools, m.supports_vision, m.cost_in_per_mtok, m.cost_out_per_mtok, m.enabled
               FROM llm_models m
               JOIN llm_providers p ON p.id = m.provider_id
              WHERE (p.company_id IS NULL OR p.company_id = ?1) AND p.enabled = 1 AND m.enabled = 1
              ORDER BY p.name ASC, m.label ASC"
        };
        self.db.with_conn(|conn| {
            let mut stmt = conn.prepare(sql).map_err(map_sqlite_err)?;
            let rows = stmt
                .query_map([company_id], row_to_model)
                .map_err(map_sqlite_err)?;
            let mut out = Vec::new();
            for r in rows {
                out.push(r.map_err(map_sqlite_err)?);
            }
            Ok(out)
        })
    }

    /* -------------------------------------------------- routes & fallbacks */

    /// Upserts a tier model route for `(company_id, agent_def_id, tier)`.
    #[allow(clippy::too_many_arguments)]
    pub fn upsert_route(
        &self,
        company_id: &str,
        agent_def_id: &str,
        tier: &str,
        model_fk: &str,
        reasoning_effort: Option<String>,
        max_tokens: Option<i64>,
        priority: i64,
    ) -> AppResult<ModelRouteRecord> {
        let id = new_id();
        self.db.with_conn(|conn| {
            conn.execute(
                "INSERT INTO model_routes
                   (id, company_id, agent_def_id, tier, model_fk, reasoning_effort, max_tokens, priority)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
                 ON CONFLICT (company_id, agent_def_id, tier) DO UPDATE SET
                   model_fk = excluded.model_fk,
                   reasoning_effort = excluded.reasoning_effort,
                   max_tokens = excluded.max_tokens,
                   priority = excluded.priority",
                params![id, company_id, agent_def_id, tier, model_fk, reasoning_effort, max_tokens, priority],
            )
            .map_err(map_sqlite_err)?;
            conn.query_row(
                "SELECT id, company_id, agent_def_id, tier, model_fk, reasoning_effort, max_tokens, priority
                   FROM model_routes
                  WHERE company_id = ?1 AND agent_def_id = ?2 AND tier = ?3",
                params![company_id, agent_def_id, tier],
                row_to_route,
            )
            .map_err(map_sqlite_err)
        })
    }

    /// Deletes a tier model route.
    pub fn delete_route(&self, company_id: &str, agent_def_id: &str, tier: &str) -> AppResult<()> {
        self.db.with_conn(|conn| {
            conn.execute(
                "DELETE FROM model_routes WHERE company_id = ?1 AND agent_def_id = ?2 AND tier = ?3",
                params![company_id, agent_def_id, tier],
            )
            .map_err(map_sqlite_err)?;
            Ok(())
        })
    }

    /// Lists all tier routes configured for `company_id`.
    pub fn list_routes(&self, company_id: &str) -> AppResult<Vec<ModelRouteRecord>> {
        self.db.with_conn(|conn| {
            let mut stmt = conn
                .prepare(
                    "SELECT id, company_id, agent_def_id, tier, model_fk, reasoning_effort, max_tokens, priority
                       FROM model_routes WHERE company_id = ?1 ORDER BY priority ASC, tier ASC",
                )
                .map_err(map_sqlite_err)?;
            let rows = stmt
                .query_map([company_id], row_to_route)
                .map_err(map_sqlite_err)?;
            let mut out = Vec::new();
            for r in rows {
                out.push(r.map_err(map_sqlite_err)?);
            }
            Ok(out)
        })
    }

    /// Finds the configured model route for `(company_id, agent_def_id, tier)`.
    pub fn find_route(
        &self,
        company_id: &str,
        agent_def_id: &str,
        tier: &str,
    ) -> AppResult<Option<ModelRouteRecord>> {
        self.db.with_conn(|conn| {
            conn.query_row(
                "SELECT id, company_id, agent_def_id, tier, model_fk, reasoning_effort, max_tokens, priority
                   FROM model_routes
                  WHERE company_id = ?1 AND agent_def_id = ?2 AND tier = ?3",
                params![company_id, agent_def_id, tier],
                row_to_route,
            )
            .optional()
            .map_err(map_sqlite_err)
        })
    }

    /// Replaces the ordered fallback model list for `(company_id, agent_def_id)`.
    pub fn set_agent_fallbacks(
        &self,
        company_id: &str,
        agent_def_id: &str,
        model_fks: &[String],
    ) -> AppResult<Vec<ModelFallbackRecord>> {
        self.db.transaction(|conn| {
            conn.execute(
                "DELETE FROM agent_model_fallbacks WHERE company_id = ?1 AND agent_def_id = ?2",
                params![company_id, agent_def_id],
            )
            .map_err(map_sqlite_err)?;
            let mut seen = HashSet::new();
            let mut position = 0i64;
            for fk in model_fks {
                if seen.insert(fk.as_str()) {
                    conn.execute(
                        "INSERT INTO agent_model_fallbacks (id, company_id, agent_def_id, position, model_fk)
                         VALUES (?1, ?2, ?3, ?4, ?5)",
                        params![new_id(), company_id, agent_def_id, position, fk],
                    )
                    .map_err(map_sqlite_err)?;
                    position += 1;
                }
            }
            Ok(())
        })?;
        self.list_agent_fallbacks(company_id, agent_def_id)
    }

    /// Lists ordered fallback models for `(company_id, agent_def_id)`.
    pub fn list_agent_fallbacks(
        &self,
        company_id: &str,
        agent_def_id: &str,
    ) -> AppResult<Vec<ModelFallbackRecord>> {
        self.db.with_conn(|conn| {
            let mut stmt = conn
                .prepare(
                    "SELECT id, company_id, agent_def_id, position, model_fk
                       FROM agent_model_fallbacks
                      WHERE company_id = ?1 AND agent_def_id = ?2
                      ORDER BY position ASC",
                )
                .map_err(map_sqlite_err)?;
            let rows = stmt
                .query_map(params![company_id, agent_def_id], |r| {
                    Ok(ModelFallbackRecord {
                        id: r.get(0)?,
                        company_id: r.get(1)?,
                        agent_def_id: r.get(2)?,
                        position: r.get(3)?,
                        model_fk: r.get(4)?,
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
}

fn row_to_provider(r: &rusqlite::Row<'_>) -> rusqlite::Result<LlmProviderRecord> {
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
}

fn row_to_provider_key(r: &rusqlite::Row<'_>) -> rusqlite::Result<LlmProviderKeyRecord> {
    Ok(LlmProviderKeyRecord {
        id: r.get(0)?,
        provider_id: r.get(1)?,
        label: r.get(2)?,
        hint: r.get(3)?,
        priority: r.get(4)?,
        enabled: r.get::<_, i64>(5)? == 1,
        created_at: r.get(6)?,
    })
}

fn row_to_model(r: &rusqlite::Row<'_>) -> rusqlite::Result<LlmModelRecord> {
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
}

fn row_to_route(r: &rusqlite::Row<'_>) -> rusqlite::Result<ModelRouteRecord> {
    Ok(ModelRouteRecord {
        id: r.get(0)?,
        company_id: r.get(1)?,
        agent_def_id: r.get(2)?,
        tier: r.get(3)?,
        model_fk: r.get(4)?,
        reasoning_effort: r.get(5)?,
        max_tokens: r.get(6)?,
        priority: r.get(7)?,
    })
}
