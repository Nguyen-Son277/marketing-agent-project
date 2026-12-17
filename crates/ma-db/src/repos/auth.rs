//! Authentication, user approval, company workspace, and session repository.

use rusqlite::{params, OptionalExtension};

use ma_core::{new_id, now_iso, prefixed_id, slugify, AppError, AppResult};

use crate::database::{map_sqlite_err, Database};
use crate::models::{
    AdminUserView, CompanyMemberView, CompanyRecord, CompanySummary, MembershipRecord, PublicUser,
    UserRecord,
};
use crate::password::{
    assert_password_strength, create_session_token, hash_password, hash_token, invalid_credentials,
    verify_password, SessionTokenValue,
};

/// Input parameters for creating a new user record.
#[derive(Debug, Clone)]
pub struct CreateUserInput {
    pub email: String,
    pub password: String,
    pub name: String,
    pub is_admin: bool,
    pub approval_status: String,
    pub account_type: String,
    pub must_change_password: bool,
}

/// Repository managing `users`, `companies`, `memberships`, and `auth_sessions`.
#[derive(Clone)]
pub struct AuthRepo {
    db: Database,
}

impl AuthRepo {
    /// Creates a new `AuthRepo` backed by `db`.
    pub fn new(db: Database) -> Self {
        Self { db }
    }

    /// Creates a new user with a scrypt-hashed password and normalized lowercase email.
    pub fn create_user(&self, input: CreateUserInput) -> AppResult<UserRecord> {
        let email = input.email.trim().to_ascii_lowercase();
        if !email.contains('@') || email.starts_with('@') || email.ends_with('@') {
            return Err(
                AppError::validation("Invalid email address.").with_key("errors.auth.emailInvalid")
            );
        }
        let name = input.name.trim();
        if name.is_empty() {
            return Err(AppError::validation("Display name is required."));
        }
        let password_hash = hash_password(&input.password)?;
        let id = prefixed_id("usr");
        let now = now_iso();

        self.db.with_conn(|conn| {
            let existing: Option<String> = conn
                .query_row("SELECT id FROM users WHERE email = ?1", [email.as_str()], |r| {
                    r.get(0)
                })
                .optional()
                .map_err(map_sqlite_err)?;
            if existing.is_some() {
                return Err(AppError::conflict("That email is already registered.")
                    .with_key("errors.auth.emailTaken"));
            }

            conn.execute(
                "INSERT INTO users (id, email, password_hash, name, is_admin, approval_status, account_type, must_change_password, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                params![
                    id,
                    email,
                    password_hash,
                    name,
                    if input.is_admin { 1 } else { 0 },
                    input.approval_status,
                    input.account_type,
                    if input.must_change_password { 1 } else { 0 },
                    now
                ],
            )
            .map_err(map_sqlite_err)?;
            Ok(())
        })?;

        self.find_user_by_id(&id)?
            .ok_or_else(|| AppError::internal("Newly created user could not be loaded."))
    }

    /// Looks up a user by ID.
    pub fn find_user_by_id(&self, id: &str) -> AppResult<Option<UserRecord>> {
        self.db.with_conn(|conn| {
            conn.query_row(
                "SELECT id, email, password_hash, name, is_admin, approval_status, account_type,
                        must_change_password, approved_at, approved_by, created_at
                   FROM users WHERE id = ?1",
                [id],
                row_to_user,
            )
            .optional()
            .map_err(map_sqlite_err)
        })
    }

    /// Looks up a user by case-insensitive email address.
    pub fn find_user_by_email(&self, email: &str) -> AppResult<Option<UserRecord>> {
        let normalized = email.trim().to_ascii_lowercase();
        self.db.with_conn(|conn| {
            conn.query_row(
                "SELECT id, email, password_hash, name, is_admin, approval_status, account_type,
                        must_change_password, approved_at, approved_by, created_at
                   FROM users WHERE email = ?1",
                [normalized.as_str()],
                row_to_user,
            )
            .optional()
            .map_err(map_sqlite_err)
        })
    }

    /// Verifies email/password credentials, optionally promoting a matching `ADMIN_EMAIL`
    /// account to approved system administrator on first valid sign-in.
    pub fn authenticate(
        &self,
        email: &str,
        password: &str,
        admin_email: Option<&str>,
    ) -> AppResult<UserRecord> {
        let Some(mut user) = self.find_user_by_email(email)? else {
            return Err(invalid_credentials());
        };
        if user.account_type == "employee" || !verify_password(password, &user.password_hash) {
            return Err(invalid_credentials());
        }
        if let Some(target_admin) = admin_email {
            if user.email.eq_ignore_ascii_case(target_admin.trim())
                && (!user.is_admin || user.approval_status != "approved")
            {
                let now = now_iso();
                self.db.with_conn(|conn| {
                    conn.execute(
                        "UPDATE users SET is_admin = 1, approval_status = 'approved',
                                approved_at = COALESCE(approved_at, ?1) WHERE id = ?2",
                        params![now, user.id],
                    )
                    .map_err(map_sqlite_err)?;
                    Ok(())
                })?;
                user = self
                    .find_user_by_id(&user.id)?
                    .ok_or_else(invalid_credentials)?;
            }
        }
        Ok(user)
    }

    /// Changes a user's password after checking the current password, clears
    /// `must_change_password`, and revokes all existing sessions atomically.
    pub fn change_password(
        &self,
        user_id: &str,
        current_password: &str,
        new_password: &str,
    ) -> AppResult<UserRecord> {
        let user = self
            .find_user_by_id(user_id)?
            .ok_or_else(|| AppError::not_found("User not found."))?;
        if !verify_password(current_password, &user.password_hash) {
            return Err(AppError::validation("Current password is incorrect."));
        }
        assert_password_strength(new_password)?;
        if current_password == new_password {
            return Err(AppError::validation(
                "New password must differ from current password.",
            ));
        }
        let next_hash = hash_password(new_password)?;
        self.db.transaction(|conn| {
            conn.execute(
                "UPDATE users SET password_hash = ?1, must_change_password = 0 WHERE id = ?2",
                params![next_hash, user_id],
            )
            .map_err(map_sqlite_err)?;
            conn.execute("DELETE FROM auth_sessions WHERE user_id = ?1", [user_id])
                .map_err(map_sqlite_err)?;
            Ok(())
        })?;
        self.find_user_by_id(user_id)?
            .ok_or_else(|| AppError::internal("Updated user could not be reloaded."))
    }

    /// Promotes an existing user to approved system administrator and writes an audit log entry.
    pub fn grant_system_admin(&self, email: &str) -> AppResult<UserRecord> {
        let user = self.find_user_by_email(email)?.ok_or_else(|| {
            AppError::not_found(format!("No registered user with email '{email}'."))
        })?;
        let now = now_iso();
        self.db.transaction(|conn| {
            conn.execute(
                "UPDATE users SET is_admin = 1, approval_status = 'approved',
                        approved_at = COALESCE(approved_at, ?1) WHERE id = ?2",
                params![now, user.id],
            )
            .map_err(map_sqlite_err)?;
            conn.execute(
                "INSERT INTO audit_log (id, company_id, user_id, action, target, payload_json, created_at)
                 VALUES (?1, NULL, ?2, 'user.grant_admin', ?3, ?4, ?5)",
                params![
                    new_id(),
                    user.id,
                    user.email,
                    serde_json::json!({ "email": user.email }).to_string(),
                    now
                ],
            )
            .map_err(map_sqlite_err)?;
            Ok(())
        })?;
        self.find_user_by_id(&user.id)?
            .ok_or_else(|| AppError::internal("Promoted user not found."))
    }

    /// Lists non-admin user accounts for the system-admin approval dashboard.
    pub fn list_users_for_admin(
        &self,
        status: Option<&str>,
        query: Option<&str>,
        page: usize,
        page_size: usize,
    ) -> AppResult<(Vec<AdminUserView>, usize)> {
        let page = page.max(1);
        let page_size = page_size.clamp(1, 100);
        let offset = (page - 1) * page_size;

        self.db.with_conn(|conn| {
            let mut clauses = vec!["is_admin = 0".to_string()];
            let mut bind_vals: Vec<String> = Vec::new();
            if let Some(st) = status.filter(|s| *s == "pending" || *s == "approved") {
                clauses.push(format!("approval_status = ?{}", bind_vals.len() + 1));
                bind_vals.push(st.to_string());
            }
            if let Some(q) = query.map(str::trim).filter(|q| !q.is_empty()) {
                let idx = bind_vals.len() + 1;
                clauses.push(format!(
                    "(lower(email) LIKE ?{idx} OR lower(name) LIKE ?{idx})"
                ));
                bind_vals.push(format!("%{}%", q.to_ascii_lowercase()));
            }
            let where_sql = clauses.join(" AND ");

            let count_sql = format!("SELECT COUNT(*) FROM users WHERE {where_sql}");
            let total: i64 = conn
                .query_row(
                    &count_sql,
                    rusqlite::params_from_iter(bind_vals.iter()),
                    |r| r.get(0),
                )
                .map_err(map_sqlite_err)?;

            let limit_idx = bind_vals.len() + 1;
            let offset_idx = bind_vals.len() + 2;
            let list_sql = format!(
                "SELECT id, email, name, is_admin, approval_status, account_type,
                        must_change_password, created_at, approved_at
                   FROM users
                  WHERE {where_sql}
                  ORDER BY CASE WHEN approval_status = 'pending' THEN 0 ELSE 1 END ASC,
                           created_at DESC, id DESC
                  LIMIT ?{limit_idx} OFFSET ?{offset_idx}"
            );
            let mut params_dyn: Vec<rusqlite::types::Value> = bind_vals
                .into_iter()
                .map(rusqlite::types::Value::Text)
                .collect();
            params_dyn.push(rusqlite::types::Value::Integer(page_size as i64));
            params_dyn.push(rusqlite::types::Value::Integer(offset as i64));

            let mut stmt = conn.prepare(&list_sql).map_err(map_sqlite_err)?;
            let rows = stmt
                .query_map(rusqlite::params_from_iter(params_dyn), |r| {
                    Ok(AdminUserView {
                        id: r.get(0)?,
                        email: r.get(1)?,
                        name: r.get(2)?,
                        is_admin: r.get::<_, i64>(3)? == 1,
                        approval_status: r.get(4)?,
                        account_type: r.get(5)?,
                        must_change_password: r.get::<_, i64>(6)? == 1,
                        created_at: r.get(7)?,
                        approved_at: r.get(8)?,
                    })
                })
                .map_err(map_sqlite_err)?;
            let mut users = Vec::new();
            for row in rows {
                users.push(row.map_err(map_sqlite_err)?);
            }
            Ok((users, total as usize))
        })
    }

    /// Approves a pending user account idempotently and records an audit event.
    pub fn approve_user(
        &self,
        admin_user_id: &str,
        target_user_id: &str,
    ) -> AppResult<(AdminUserView, bool)> {
        let now = now_iso();
        let changed = self.db.transaction(|conn| {
            let existing: Option<(String, i64)> = conn
                .query_row(
                    "SELECT approval_status, is_admin FROM users WHERE id = ?1",
                    [target_user_id],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()
                .map_err(map_sqlite_err)?;
            let Some((status, is_admin)) = existing else {
                return Err(AppError::not_found("User not found."));
            };
            if is_admin == 1 {
                return Err(AppError::conflict("Cannot approve a system admin account."));
            }
            if status == "approved" {
                return Ok(false);
            }
            conn.execute(
                "UPDATE users SET approval_status = 'approved', approved_at = ?1, approved_by = ?2 WHERE id = ?3",
                params![now, admin_user_id, target_user_id],
            )
            .map_err(map_sqlite_err)?;
            conn.execute(
                "INSERT INTO audit_log (id, company_id, user_id, action, target, payload_json, created_at)
                 VALUES (?1, NULL, ?2, 'admin.approve_user', ?3, '{}', ?4)",
                params![new_id(), admin_user_id, target_user_id, now],
            )
            .map_err(map_sqlite_err)?;
            Ok(true)
        })?;

        let u = self
            .find_user_by_id(target_user_id)?
            .ok_or_else(|| AppError::not_found("User not found."))?;
        Ok((
            AdminUserView {
                id: u.id,
                email: u.email,
                name: u.name,
                is_admin: u.is_admin,
                approval_status: u.approval_status,
                account_type: u.account_type,
                must_change_password: u.must_change_password,
                created_at: u.created_at,
                approved_at: u.approved_at,
            },
            changed,
        ))
    }

    /// Creates and persists a browser authentication session for `user_id`.
    pub fn create_session(&self, user_id: &str, ttl_days: u32) -> AppResult<SessionTokenValue> {
        let token = create_session_token(ttl_days);
        let now = now_iso();
        self.db.with_conn(|conn| {
            conn.execute(
                "INSERT INTO auth_sessions (id, user_id, token_hash, created_at, expires_at, last_seen_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![token.session_id, user_id, token.token_hash, now, token.expires_at, now],
            )
            .map_err(map_sqlite_err)?;
            Ok(())
        })?;
        Ok(token)
    }

    /// Resolves a raw `ma_session` cookie token to its `PublicUser`, pruning expired sessions.
    pub fn resolve_session(&self, raw_token: &str) -> AppResult<Option<PublicUser>> {
        let token_hash = hash_token(raw_token);
        let now = now_iso();
        self.db.with_conn(|conn| {
            let row: Option<(String, String, String)> = conn
                .query_row(
                    "SELECT id, user_id, expires_at FROM auth_sessions WHERE token_hash = ?1",
                    [token_hash.as_str()],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .optional()
                .map_err(map_sqlite_err)?;
            let Some((session_id, user_id, expires_at)) = row else {
                return Ok(None);
            };
            if expires_at <= now {
                let _ = conn.execute("DELETE FROM auth_sessions WHERE id = ?1", [session_id]);
                return Ok(None);
            }
            let _ = conn.execute(
                "UPDATE auth_sessions SET last_seen_at = ?1 WHERE id = ?2",
                params![now, session_id],
            );
            let user = conn
                .query_row(
                    "SELECT id, email, password_hash, name, is_admin, approval_status, account_type,
                            must_change_password, approved_at, approved_by, created_at
                       FROM users WHERE id = ?1 AND account_type = 'user'",
                    [user_id.as_str()],
                    row_to_user,
                )
                .optional()
                .map_err(map_sqlite_err)?;
            Ok(user.as_ref().map(PublicUser::from))
        })
    }

    /// Deletes a single session by raw cookie token.
    pub fn delete_session_by_token(&self, raw_token: &str) -> AppResult<()> {
        let token_hash = hash_token(raw_token);
        self.db.with_conn(|conn| {
            conn.execute(
                "DELETE FROM auth_sessions WHERE token_hash = ?1",
                [token_hash.as_str()],
            )
            .map_err(map_sqlite_err)?;
            Ok(())
        })
    }

    /// Revokes every active session belonging to `user_id`.
    pub fn delete_sessions_for_user(&self, user_id: &str) -> AppResult<()> {
        self.db.with_conn(|conn| {
            conn.execute("DELETE FROM auth_sessions WHERE user_id = ?1", [user_id])
                .map_err(map_sqlite_err)?;
            Ok(())
        })
    }

    /// Purges all expired rows from `auth_sessions` and returns the number removed.
    pub fn purge_expired_sessions(&self) -> AppResult<usize> {
        let now = now_iso();
        self.db.with_conn(|conn| {
            let deleted = conn
                .execute("DELETE FROM auth_sessions WHERE expires_at <= ?1", [now])
                .map_err(map_sqlite_err)?;
            Ok(deleted)
        })
    }

    /* ----------------------------------------------------------- companies */

    /// Creates a new company with a unique slug and adds `owner_user_id` as `owner`.
    pub fn create_company(&self, name: &str, owner_user_id: &str) -> AppResult<CompanyRecord> {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Err(AppError::validation("Company name is required."));
        }
        let base_slug = slugify(trimmed);
        let id = prefixed_id("cmp");
        let now = now_iso();

        self.db.transaction(|conn| {
            let mut slug = base_slug.clone();
            let mut suffix = 2u32;
            while conn
                .query_row("SELECT 1 FROM companies WHERE slug = ?1", [&slug], |_| {
                    Ok(1)
                })
                .optional()
                .map_err(map_sqlite_err)?
                .is_some()
            {
                slug = format!("{base_slug}-{suffix}");
                suffix += 1;
            }
            conn.execute(
                "INSERT INTO companies (id, name, slug, created_at) VALUES (?1, ?2, ?3, ?4)",
                params![id, trimmed, slug, now],
            )
            .map_err(map_sqlite_err)?;
            conn.execute(
                "INSERT INTO memberships (id, company_id, user_id, role, created_at)
                 VALUES (?1, ?2, ?3, 'owner', ?4)",
                params![new_id(), id, owner_user_id, now],
            )
            .map_err(map_sqlite_err)?;
            Ok(())
        })?;

        self.find_company_by_id(&id)?
            .ok_or_else(|| AppError::internal("Created company could not be loaded."))
    }

    /// Creates a company row without attaching an owner membership (used by headless CLI seeding).
    pub fn create_company_standalone(&self, name: &str) -> AppResult<CompanyRecord> {
        let trimmed = name.trim();
        let slug = slugify(trimmed);
        let id = prefixed_id("cmp");
        let now = now_iso();
        self.db.with_conn(|conn| {
            conn.execute(
                "INSERT INTO companies (id, name, slug, created_at) VALUES (?1, ?2, ?3, ?4)",
                params![id, trimmed, slug, now],
            )
            .map_err(map_sqlite_err)?;
            Ok(())
        })?;
        self.find_company_by_id(&id)?
            .ok_or_else(|| AppError::internal("Created company could not be loaded."))
    }

    /// Finds a company by ID.
    pub fn find_company_by_id(&self, id: &str) -> AppResult<Option<CompanyRecord>> {
        self.db.with_conn(|conn| {
            conn.query_row(
                "SELECT id, name, slug, created_at FROM companies WHERE id = ?1",
                [id],
                |r| {
                    Ok(CompanyRecord {
                        id: r.get(0)?,
                        name: r.get(1)?,
                        slug: r.get(2)?,
                        created_at: r.get(3)?,
                    })
                },
            )
            .optional()
            .map_err(map_sqlite_err)
        })
    }

    /// Finds a company by unique slug.
    pub fn find_company_by_slug(&self, slug: &str) -> AppResult<Option<CompanyRecord>> {
        self.db.with_conn(|conn| {
            conn.query_row(
                "SELECT id, name, slug, created_at FROM companies WHERE slug = ?1",
                [slug],
                |r| {
                    Ok(CompanyRecord {
                        id: r.get(0)?,
                        name: r.get(1)?,
                        slug: r.get(2)?,
                        created_at: r.get(3)?,
                    })
                },
            )
            .optional()
            .map_err(map_sqlite_err)
        })
    }

    /// Updates a company's display name without modifying its immutable `slug`.
    pub fn rename_company(&self, company_id: &str, name: &str) -> AppResult<CompanyRecord> {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Err(AppError::validation("Company name cannot be empty."));
        }
        self.db.with_conn(|conn| {
            let changed = conn
                .execute(
                    "UPDATE companies SET name = ?1 WHERE id = ?2",
                    params![trimmed, company_id],
                )
                .map_err(map_sqlite_err)?;
            if changed == 0 {
                return Err(AppError::not_found("Company not found."));
            }
            Ok(())
        })?;
        self.find_company_by_id(company_id)?
            .ok_or_else(|| AppError::not_found("Company not found."))
    }

    /// Permanently deletes a company and cascades to tenant-scoped tables.
    pub fn delete_company(&self, company_id: &str) -> AppResult<()> {
        self.db.transaction(|conn| {
            // Clean FTS5 virtual table entries before cascading kb_chunks deletion.
            conn.execute(
                "DELETE FROM kb_chunks_fts WHERE company_id = ?1",
                [company_id],
            )
            .map_err(map_sqlite_err)?;
            let changed = conn
                .execute("DELETE FROM companies WHERE id = ?1", [company_id])
                .map_err(map_sqlite_err)?;
            if changed == 0 {
                return Err(AppError::not_found("Company not found."));
            }
            Ok(())
        })
    }

    /// Upserts a membership binding `user_id` to `company_id` with `role`.
    pub fn add_membership(
        &self,
        company_id: &str,
        user_id: &str,
        role: &str,
    ) -> AppResult<MembershipRecord> {
        let id = new_id();
        let now = now_iso();
        self.db.with_conn(|conn| {
            conn.execute(
                "INSERT INTO memberships (id, company_id, user_id, role, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT (company_id, user_id) DO UPDATE SET role = excluded.role",
                params![id, company_id, user_id, role, now],
            )
            .map_err(map_sqlite_err)?;
            Ok(())
        })?;
        self.membership(company_id, user_id)?
            .ok_or_else(|| AppError::internal("Failed to read created membership."))
    }

    /// Counts how many `'owner'` memberships exist in `company_id`.
    pub fn count_owners(&self, company_id: &str) -> AppResult<i64> {
        self.db.with_conn(|conn| {
            conn.query_row(
                "SELECT COUNT(*) FROM memberships WHERE company_id = ?1 AND role = 'owner'",
                [company_id],
                |r| r.get(0),
            )
            .map_err(map_sqlite_err)
        })
    }

    /// Updates a member's role while ensuring the last company owner cannot be demoted.
    pub fn update_membership_role(
        &self,
        company_id: &str,
        user_id: &str,
        role: &str,
    ) -> AppResult<MembershipRecord> {
        if !matches!(role, "owner" | "admin" | "member" | "viewer") {
            return Err(AppError::validation(
                "Role must be one of: owner, admin, member, viewer.",
            ));
        }
        let existing = self
            .membership(company_id, user_id)?
            .ok_or_else(|| AppError::not_found("Company member not found."))?;
        if existing.role == "owner" && role != "owner" && self.count_owners(company_id)? <= 1 {
            return Err(AppError::conflict(
                "Cannot demote the last owner of the company.",
            ));
        }
        self.db.with_conn(|conn| {
            conn.execute(
                "UPDATE memberships SET role = ?1 WHERE company_id = ?2 AND user_id = ?3",
                params![role, company_id, user_id],
            )
            .map_err(map_sqlite_err)?;
            Ok(())
        })?;
        self.membership(company_id, user_id)?
            .ok_or_else(|| AppError::not_found("Company member not found."))
    }

    /// Removes a member from `company_id`, refusing to remove the last owner.
    pub fn remove_membership(&self, company_id: &str, user_id: &str) -> AppResult<()> {
        let existing = self
            .membership(company_id, user_id)?
            .ok_or_else(|| AppError::not_found("Company member not found."))?;
        if existing.role == "owner" && self.count_owners(company_id)? <= 1 {
            return Err(AppError::conflict(
                "Cannot remove the last owner of the company.",
            ));
        }
        self.db.with_conn(|conn| {
            conn.execute(
                "DELETE FROM memberships WHERE company_id = ?1 AND user_id = ?2",
                params![company_id, user_id],
            )
            .map_err(map_sqlite_err)?;
            Ok(())
        })
    }

    /// Looks up a user's membership in a specific company.
    pub fn membership(
        &self,
        company_id: &str,
        user_id: &str,
    ) -> AppResult<Option<MembershipRecord>> {
        self.db.with_conn(|conn| {
            conn.query_row(
                "SELECT id, company_id, user_id, role, created_at
                   FROM memberships WHERE company_id = ?1 AND user_id = ?2",
                params![company_id, user_id],
                |r| {
                    Ok(MembershipRecord {
                        id: r.get(0)?,
                        company_id: r.get(1)?,
                        user_id: r.get(2)?,
                        role: r.get(3)?,
                        created_at: r.get(4)?,
                    })
                },
            )
            .optional()
            .map_err(map_sqlite_err)
        })
    }

    /// Lists every company workspace in creation order (used by maintenance CLI commands).
    pub fn list_all_companies(&self) -> AppResult<Vec<CompanyRecord>> {
        self.db.with_conn(|conn| {
            let mut stmt = conn
                .prepare(
                    "SELECT id, name, slug, created_at
                       FROM companies
                      ORDER BY created_at ASC, name ASC",
                )
                .map_err(map_sqlite_err)?;
            let rows = stmt
                .query_map([], |r| {
                    Ok(CompanyRecord {
                        id: r.get(0)?,
                        name: r.get(1)?,
                        slug: r.get(2)?,
                        created_at: r.get(3)?,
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

    /// Lists all companies a user belongs to alongside their role.
    pub fn list_companies_for_user(&self, user_id: &str) -> AppResult<Vec<CompanySummary>> {
        self.db.with_conn(|conn| {
            let mut stmt = conn
                .prepare(
                    "SELECT c.id, c.name, c.slug, m.role
                       FROM memberships m
                       JOIN companies c ON c.id = m.company_id
                      WHERE m.user_id = ?1
                      ORDER BY c.created_at ASC, c.name ASC",
                )
                .map_err(map_sqlite_err)?;
            let rows = stmt
                .query_map([user_id], |r| {
                    Ok(CompanySummary {
                        id: r.get(0)?,
                        name: r.get(1)?,
                        slug: r.get(2)?,
                        role: r.get(3)?,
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

    /// Lists all members of a company with display names and roles.
    pub fn list_company_members(&self, company_id: &str) -> AppResult<Vec<CompanyMemberView>> {
        self.db.with_conn(|conn| {
            let mut stmt = conn
                .prepare(
                    "SELECT m.id, u.id, u.email, u.name, m.role, m.created_at
                       FROM memberships m
                       JOIN users u ON u.id = m.user_id
                      WHERE m.company_id = ?1
                      ORDER BY m.created_at ASC",
                )
                .map_err(map_sqlite_err)?;
            let rows = stmt
                .query_map([company_id], |r| {
                    Ok(CompanyMemberView {
                        id: r.get(0)?,
                        user_id: r.get(1)?,
                        email: r.get(2)?,
                        name: r.get(3)?,
                        role: r.get(4)?,
                        created_at: r.get(5)?,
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

fn row_to_user(r: &rusqlite::Row<'_>) -> rusqlite::Result<UserRecord> {
    Ok(UserRecord {
        id: r.get(0)?,
        email: r.get(1)?,
        password_hash: r.get(2)?,
        name: r.get(3)?,
        is_admin: r.get::<_, i64>(4)? == 1,
        approval_status: r.get(5)?,
        account_type: r.get(6)?,
        must_change_password: r.get::<_, i64>(7)? == 1,
        approved_at: r.get(8)?,
        approved_by: r.get(9)?,
        created_at: r.get(10)?,
    })
}
