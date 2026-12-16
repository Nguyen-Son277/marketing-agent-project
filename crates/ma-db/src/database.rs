//! Thread-safe SQLite database handle with WAL mode, foreign keys, and migration runner.

use std::collections::HashSet;
use std::fs;
use std::path::Path;
use std::sync::Arc;

use parking_lot::Mutex;
use rusqlite::{Connection, OpenFlags};

use ma_core::{now_iso, AppError, AppResult};

use crate::migrations::MIGRATIONS;

/// Shared handle to the single-writer SQLite WAL connection.
///
/// Transactions must stay brief and never span `.await` points.
#[derive(Clone)]
pub struct Database {
    conn: Arc<Mutex<Connection>>,
}

impl Database {
    /// Opens (or creates) a SQLite database at `path` (or `":memory:"`), configures
    /// WAL pragmas, and applies any pending migrations.
    pub fn open(path: &str) -> AppResult<Self> {
        let conn = if path == ":memory:" {
            Connection::open_in_memory()
        } else {
            if let Some(parent) = Path::new(path).parent() {
                if !parent.as_os_str().is_empty() {
                    fs::create_dir_all(parent).map_err(|e| {
                        AppError::internal(format!("Failed to create database directory: {e}"))
                    })?;
                }
            }
            Connection::open_with_flags(
                path,
                OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_CREATE,
            )
        }
        .map_err(|e| AppError::internal(format!("Failed to open SQLite database '{path}': {e}")))?;

        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA synchronous = NORMAL;
             PRAGMA foreign_keys = ON;
             PRAGMA busy_timeout = 5000;",
        )
        .map_err(|e| AppError::internal(format!("Failed to configure SQLite pragmas: {e}")))?;

        let db = Self {
            conn: Arc::new(Mutex::new(conn)),
        };
        db.apply_migrations()?;
        Ok(db)
    }

    /// Executes a closure with exclusive access to the underlying `rusqlite::Connection`.
    pub fn with_conn<F, T>(&self, f: F) -> AppResult<T>
    where
        F: FnOnce(&Connection) -> AppResult<T>,
    {
        let guard = self.conn.lock();
        f(&guard)
    }

    /// Executes a closure inside an atomic SQLite `IMMEDIATE` transaction.
    pub fn transaction<F, T>(&self, f: F) -> AppResult<T>
    where
        F: FnOnce(&Connection) -> AppResult<T>,
    {
        let guard = self.conn.lock();
        guard
            .execute_batch("BEGIN IMMEDIATE;")
            .map_err(map_sqlite_err)?;
        match f(&guard) {
            Ok(value) => {
                guard.execute_batch("COMMIT;").map_err(map_sqlite_err)?;
                Ok(value)
            }
            Err(err) => {
                let _ = guard.execute_batch("ROLLBACK;");
                Err(err)
            }
        }
    }

    /// Lists all migration identifiers recorded in `schema_migrations`.
    pub fn applied_migrations(&self) -> AppResult<Vec<String>> {
        self.with_conn(|conn| {
            let mut stmt = conn
                .prepare("SELECT id FROM schema_migrations ORDER BY applied_at ASC, id ASC")
                .map_err(map_sqlite_err)?;
            let rows = stmt
                .query_map([], |row| row.get::<_, String>(0))
                .map_err(map_sqlite_err)?;
            let mut out = Vec::new();
            for row in rows {
                out.push(row.map_err(map_sqlite_err)?);
            }
            Ok(out)
        })
    }

    /// Flushes and truncates the SQLite WAL journal into the main database file.
    ///
    /// Called during graceful shutdown so container restarts and volume snapshots
    /// observe a clean, self-contained database file.
    pub fn checkpoint_truncate(&self) -> AppResult<()> {
        self.with_conn(|conn| {
            conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")
                .map_err(map_sqlite_err)?;
            Ok(())
        })
    }

    /// Applies every unapplied migration from [`MIGRATIONS`] in declaration order.
    fn apply_migrations(&self) -> AppResult<()> {
        let guard = self.conn.lock();
        guard
            .execute_batch(
                "CREATE TABLE IF NOT EXISTS schema_migrations (
                    id         TEXT PRIMARY KEY,
                    applied_at TEXT NOT NULL,
                    statements INTEGER NOT NULL
                );",
            )
            .map_err(map_sqlite_err)?;

        let mut applied = HashSet::new();
        {
            let mut stmt = guard
                .prepare("SELECT id FROM schema_migrations")
                .map_err(map_sqlite_err)?;
            let rows = stmt
                .query_map([], |row| row.get::<_, String>(0))
                .map_err(map_sqlite_err)?;
            for row in rows {
                applied.insert(row.map_err(map_sqlite_err)?);
            }
        }

        for migration in MIGRATIONS {
            if applied.contains(migration.id) {
                continue;
            }
            let stmt_count = migration
                .sql
                .split(';')
                .filter(|s| !s.trim().is_empty())
                .count() as i64;
            guard.execute_batch("BEGIN;").map_err(map_sqlite_err)?;
            if let Err(err) = guard.execute_batch(migration.sql) {
                let _ = guard.execute_batch("ROLLBACK;");
                return Err(AppError::internal(format!(
                    "Migration '{}' failed: {err}",
                    migration.id
                )));
            }
            if let Err(err) = guard.execute(
                "INSERT INTO schema_migrations (id, applied_at, statements) VALUES (?1, ?2, ?3)",
                rusqlite::params![migration.id, now_iso(), stmt_count],
            ) {
                let _ = guard.execute_batch("ROLLBACK;");
                return Err(AppError::internal(format!(
                    "Recording migration '{}' failed: {err}",
                    migration.id
                )));
            }
            guard.execute_batch("COMMIT;").map_err(map_sqlite_err)?;
        }

        Ok(())
    }
}

/// Converts a `rusqlite::Error` into an `AppError`, mapping unique-constraint violations to `409 Conflict`.
pub fn map_sqlite_err(err: rusqlite::Error) -> AppError {
    if let rusqlite::Error::SqliteFailure(sqlite_err, ref detail) = err {
        if sqlite_err.code == rusqlite::ErrorCode::ConstraintViolation {
            let msg = detail.as_deref().unwrap_or("Database constraint violation");
            if msg.contains("UNIQUE") {
                return AppError::conflict(msg);
            }
            return AppError::validation(msg);
        }
    }
    AppError::internal(format!("Database error: {err}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opens_memory_db_applies_all_migrations_and_omits_daily_reports() {
        let db = Database::open(":memory:").expect("open in-memory db");
        let applied = db.applied_migrations().expect("list migrations");
        assert_eq!(applied.len(), MIGRATIONS.len());
        assert!(applied.contains(&"0031_drop_daily_reports".to_string()));
        assert!(!applied.contains(&"0013_daily_reports".to_string()));

        // Verify FTS5 virtual table works and daily_report_* tables do not exist.
        db.with_conn(|conn| {
            let daily_count: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name LIKE 'daily_report_%'",
                    [],
                    |row| row.get(0),
                )
                .map_err(map_sqlite_err)?;
            assert_eq!(daily_count, 0);

            let fts_exists: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name = 'kb_chunks_fts'",
                    [],
                    |row| row.get(0),
                )
                .map_err(map_sqlite_err)?;
            assert_eq!(fts_exists, 1);
            Ok(())
        })
        .expect("inspect sqlite_master");
    }

    #[test]
    fn checkpoint_truncate_flushes_file_wal_cleanly() {
        let dir = std::env::temp_dir().join(format!("ma-db-wal-test-{}", ma_core::new_id()));
        std::fs::create_dir_all(&dir).expect("create temp dir");
        let db_path = dir.join("test.db");
        let db = Database::open(db_path.to_str().unwrap()).expect("open file db");
        db.checkpoint_truncate()
            .expect("wal_checkpoint(TRUNCATE) should succeed on file WAL database");
        drop(db);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
