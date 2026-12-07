use std::{future::Future, pin::Pin};

use chrono::Utc;
use sea_orm::{
    ConnectionTrait, DatabaseConnection, DatabaseTransaction, Statement, TransactionError,
    TransactionTrait,
};

use crate::error::ApiError;

/// Ejecuta una operación asíncrona dentro de una transacción de base de datos.
/// Si el cierre retorna `Err(ApiError)`, la transacción hace rollback automático.
pub async fn run_in_tx<F, T>(db: &DatabaseConnection, f: F) -> Result<T, ApiError>
where
    F: for<'c> FnOnce(
            &'c DatabaseTransaction,
        ) -> Pin<Box<dyn Future<Output = Result<T, ApiError>> + Send + 'c>>
        + Send,
    T: Send,
{
    db.transaction::<_, T, ApiError>(f)
        .await
        .map_err(|err| match err {
            TransactionError::Connection(db_err) => ApiError::from(db_err),
            TransactionError::Transaction(api_err) => api_err,
        })
}

/// Paso de migración incremental con SQL de subida (`up`) y reversión (`down`).
#[derive(Debug, Clone)]
pub struct MigrationStep {
    pub id: String,
    pub up_sql: String,
    pub down_sql: String,
}

/// Registro de una migración aplicada en `_flowrust_migrations`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MigrationRecord {
    pub id: String,
    pub applied_at: String,
    pub checksum: String,
    pub execution_ms: i64,
}

/// Calcula un checksum determinista (FNV-1a 64-bit hex) para detectar cambios en el SQL.
pub fn compute_checksum(sql: &str) -> String {
    let mut hash: u64 = 0xcbf29ce484222325;
    for byte in sql.as_bytes() {
        hash ^= *byte as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("{hash:016x}")
}

/// Gestor de migraciones incrementales con tabla de historial `_flowrust_migrations`.
pub struct Migrator;

impl Migrator {
    pub async fn ensure_history_table(db: &DatabaseConnection) -> Result<(), ApiError> {
        let backend = db.get_database_backend();
        let sql = "CREATE TABLE IF NOT EXISTS _flowrust_migrations (id VARCHAR(191) PRIMARY KEY NOT NULL, applied_at VARCHAR(64) NOT NULL, checksum VARCHAR(64) NOT NULL DEFAULT '', execution_ms BIGINT NOT NULL DEFAULT 0)";
        db.execute(Statement::from_string(backend, sql.to_string()))
            .await?;
        for alter in [
            "ALTER TABLE _flowrust_migrations ADD COLUMN checksum VARCHAR(64) NOT NULL DEFAULT ''",
            "ALTER TABLE _flowrust_migrations ADD COLUMN execution_ms BIGINT NOT NULL DEFAULT 0",
        ] {
            let _ = db
                .execute(Statement::from_string(backend, alter.to_string()))
                .await;
        }
        Ok(())
    }

    pub async fn history(db: &DatabaseConnection) -> Result<Vec<MigrationRecord>, ApiError> {
        Self::ensure_history_table(db).await?;
        let backend = db.get_database_backend();
        let rows = db
            .query_all(Statement::from_string(
                backend,
                "SELECT id, applied_at, checksum, execution_ms FROM _flowrust_migrations ORDER BY id ASC".to_string(),
            ))
            .await?;

        let mut records = Vec::with_capacity(rows.len());
        for row in rows {
            let id: String = row.try_get("", "id")?;
            let applied_at: String = row.try_get("", "applied_at")?;
            let checksum: String = row.try_get("", "checksum").unwrap_or_default();
            let execution_ms: i64 = row.try_get("", "execution_ms").unwrap_or(0);
            records.push(MigrationRecord {
                id,
                applied_at,
                checksum,
                execution_ms,
            });
        }
        Ok(records)
    }

    pub async fn applied_migrations(db: &DatabaseConnection) -> Result<Vec<String>, ApiError> {
        Self::ensure_history_table(db).await?;
        let backend = db.get_database_backend();
        let rows = db
            .query_all(Statement::from_string(
                backend,
                "SELECT id FROM _flowrust_migrations ORDER BY id ASC".to_string(),
            ))
            .await?;

        let mut ids = Vec::with_capacity(rows.len());
        for row in rows {
            let id: String = row.try_get("", "id")?;
            ids.push(id);
        }
        Ok(ids)
    }

    /// Aplica en orden todas las migraciones pendientes y las registra en `_flowrust_migrations`.
    pub async fn migrate_up(
        db: &DatabaseConnection,
        steps: &[MigrationStep],
    ) -> Result<Vec<String>, ApiError> {
        let applied = Self::applied_migrations(db).await?;
        let backend = db.get_database_backend();
        let mut newly_applied = Vec::new();

        for step in steps {
            if applied.contains(&step.id) {
                continue;
            }
            let now = Utc::now().to_rfc3339();
            let id_clone = step.id.clone();
            let up_sql = step.up_sql.clone();
            let checksum = compute_checksum(&up_sql);
            let started = std::time::Instant::now();

fn adapt_sql_for_backend(sql: &str, backend: sea_orm::DbBackend) -> String {
    match backend {
        sea_orm::DbBackend::Postgres => {
            sql.replace("INTEGER PRIMARY KEY AUTOINCREMENT", "SERIAL PRIMARY KEY")
                .replace("integer primary key autoincrement", "SERIAL PRIMARY KEY")
        }
        sea_orm::DbBackend::MySql => {
            sql.replace("INTEGER PRIMARY KEY AUTOINCREMENT", "INT AUTO_INCREMENT PRIMARY KEY")
                .replace("integer primary key autoincrement", "INT AUTO_INCREMENT PRIMARY KEY")
        }
        _ => sql.to_string(),
    }
}

            run_in_tx(db, |tx| {
                Box::pin(async move {
                    let adapted = adapt_sql_for_backend(&up_sql, backend);
                    for stmt in adapted.split(';').map(str::trim).filter(|s| !s.is_empty()) {
                        tx.execute(Statement::from_string(backend, stmt.to_string())).await?;
                    }
                    let elapsed_ms = started.elapsed().as_millis() as i64;
                    let insert_sql = if backend == sea_orm::DbBackend::MySql {
                        "INSERT INTO _flowrust_migrations (id, applied_at, checksum, execution_ms) VALUES (?, ?, ?, ?)"
                    } else {
                        "INSERT INTO _flowrust_migrations (id, applied_at, checksum, execution_ms) VALUES ($1, $2, $3, $4)"
                    };
                    tx.execute(Statement::from_sql_and_values(
                        backend,
                        insert_sql,
                        [
                            id_clone.into(),
                            now.into(),
                            checksum.into(),
                            elapsed_ms.into(),
                        ],
                    ))
                    .await?;
                    Ok(())
                })
            })
            .await?;

            newly_applied.push(step.id.clone());
        }

        Ok(newly_applied)
    }

    /// Revierte la última migración aplicada usando su `down_sql`.
    pub async fn migrate_down(
        db: &DatabaseConnection,
        steps: &[MigrationStep],
    ) -> Result<Option<String>, ApiError> {
        let applied = Self::applied_migrations(db).await?;
        let Some(last_id) = applied.last().cloned() else {
            return Ok(None);
        };

        let Some(step) = steps.iter().find(|s| s.id == last_id) else {
            return Err(ApiError::not_found(format!(
                "No se encontró definición de rollback para la migración '{last_id}'"
            )));
        };

        let backend = db.get_database_backend();
        let down_sql = step.down_sql.clone();
        let id_clone = last_id.clone();

        run_in_tx(db, |tx| {
            Box::pin(async move {
                tx.execute(Statement::from_string(backend, down_sql)).await?;
                let delete_sql = if backend == sea_orm::DbBackend::MySql {
                    "DELETE FROM _flowrust_migrations WHERE id = ?"
                } else {
                    "DELETE FROM _flowrust_migrations WHERE id = $1"
                };
                tx.execute(Statement::from_sql_and_values(
                    backend,
                    delete_sql,
                    [id_clone.into()],
                ))
                .await?;
                Ok(())
            })
        })
        .await?;

        Ok(Some(last_id))
    }

    /// Revierte las últimas `count` migraciones aplicadas en orden inverso.
    pub async fn rollback(
        db: &DatabaseConnection,
        steps: &[MigrationStep],
        count: usize,
    ) -> Result<Vec<String>, ApiError> {
        let mut reverted = Vec::new();
        for _ in 0..count {
            match Self::migrate_down(db, steps).await? {
                Some(id) => reverted.push(id),
                None => break,
            }
        }
        Ok(reverted)
    }

    /// Revierte todas las migraciones aplicadas y vuelve a ejecutar `migrate_up` desde cero.
    pub async fn fresh(
        db: &DatabaseConnection,
        steps: &[MigrationStep],
    ) -> Result<Vec<String>, ApiError> {
        let applied = Self::applied_migrations(db).await?;
        let _ = Self::rollback(db, steps, applied.len()).await?;
        Self::migrate_up(db, steps).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sea_orm::Database;

    #[tokio::test]
    async fn migrator_up_and_down_tracks_history() {
        let db = Database::connect("sqlite::memory:").await.unwrap();
        let steps = vec![
            MigrationStep {
                id: "001_create_users".to_string(),
                up_sql: "CREATE TABLE IF NOT EXISTS users (id INTEGER PRIMARY KEY NOT NULL, email TEXT NOT NULL)".to_string(),
                down_sql: "DROP TABLE IF EXISTS users".to_string(),
            },
            MigrationStep {
                id: "002_create_tasks".to_string(),
                up_sql: "CREATE TABLE IF NOT EXISTS tasks (id INTEGER PRIMARY KEY NOT NULL, title TEXT NOT NULL)".to_string(),
                down_sql: "DROP TABLE IF EXISTS tasks".to_string(),
            },
        ];

        let applied1 = Migrator::migrate_up(&db, &steps).await.unwrap();
        assert_eq!(applied1, vec!["001_create_users", "002_create_tasks"]);

        // Segunda ejecución es idempotente
        let applied2 = Migrator::migrate_up(&db, &steps).await.unwrap();
        assert!(applied2.is_empty());

        // Rollback revierte 002_create_tasks
        let reverted = Migrator::migrate_down(&db, &steps).await.unwrap();
        assert_eq!(reverted.as_deref(), Some("002_create_tasks"));

        let remaining = Migrator::applied_migrations(&db).await.unwrap();
        assert_eq!(remaining, vec!["001_create_users"]);
    }

    #[tokio::test]
    async fn run_in_tx_rolls_back_on_error() {
        let db = Database::connect("sqlite::memory:").await.unwrap();
        let backend = db.get_database_backend();
        db.execute(Statement::from_string(
            backend,
            "CREATE TABLE items (id INTEGER PRIMARY KEY)".to_string(),
        ))
        .await
        .unwrap();

        let res: Result<(), ApiError> = run_in_tx(&db, |tx| {
            Box::pin(async move {
                tx.execute(Statement::from_string(
                    backend,
                    "INSERT INTO items (id) VALUES (1)".to_string(),
                ))
                .await?;
                Err(ApiError::bad_request("force rollback"))
            })
        })
        .await;
        assert!(res.is_err());

        let count = db
            .query_all(Statement::from_string(
                backend,
                "SELECT id FROM items".to_string(),
            ))
            .await
            .unwrap();
        assert!(count.is_empty());
    }
}
