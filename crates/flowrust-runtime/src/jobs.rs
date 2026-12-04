use std::{
    future::Future,
    pin::Pin,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};

use async_trait::async_trait;
use tokio::sync::mpsc;

use crate::error::ApiError;

/// Contrato para tareas en segundo plano ejecutadas de forma asíncrona.
#[async_trait]
pub trait BackgroundJob: Send + Sync + 'static {
    fn name(&self) -> &'static str;
    async fn run(&self) -> Result<(), ApiError>;
}

struct FnJob {
    name: &'static str,
    fut_fn: Box<dyn FnOnce() -> Pin<Box<dyn Future<Output = Result<(), ApiError>> + Send>> + Send>,
}

/// Cola ligera en memoria para despachar trabajos asíncronos sin bloquear respuestas HTTP.
#[derive(Clone)]
pub struct JobQueue {
    tx: mpsc::Sender<Box<dyn FnOnce() -> Pin<Box<dyn Future<Output = ()> + Send>> + Send>>,
    completed: Arc<AtomicU64>,
}

impl JobQueue {
    pub fn new(capacity: usize) -> Self {
        let (tx, mut rx) = mpsc::channel::<
            Box<dyn FnOnce() -> Pin<Box<dyn Future<Output = ()> + Send>> + Send>,
        >(capacity.max(1));
        let completed = Arc::new(AtomicU64::new(0));
        let completed_worker = Arc::clone(&completed);

        tokio::spawn(async move {
            while let Some(task_fn) = rx.recv().await {
                task_fn().await;
                completed_worker.fetch_add(1, Ordering::Relaxed);
            }
        });

        Self { tx, completed }
    }

    pub async fn enqueue<J: BackgroundJob>(&self, job: J) -> Result<(), ApiError> {
        let job = Arc::new(job);
        let fut = Box::new(move || {
            let job = Arc::clone(&job);
            Box::pin(async move {
                let name = job.name();
                if let Err(err) = job.run().await {
                    tracing::error!(job = name, error = %err, "background_job_failed");
                } else {
                    tracing::info!(job = name, "background_job_completed");
                }
            }) as Pin<Box<dyn Future<Output = ()> + Send>>
        });

        self.tx
            .send(fut)
            .await
            .map_err(|_| ApiError::internal("La cola de trabajos en segundo plano está cerrada"))
    }

    pub async fn enqueue_fn<F, Fut>(&self, name: &'static str, f: F) -> Result<(), ApiError>
    where
        F: FnOnce() -> Fut + Send + 'static,
        Fut: Future<Output = Result<(), ApiError>> + Send + 'static,
    {
        let job = FnJob {
            name,
            fut_fn: Box::new(move || Box::pin(f())),
        };
        let task = Box::new(move || {
            Box::pin(async move {
                let n = job.name;
                if let Err(err) = (job.fut_fn)().await {
                    tracing::error!(job = n, error = %err, "background_job_failed");
                } else {
                    tracing::info!(job = n, "background_job_completed");
                }
            }) as Pin<Box<dyn Future<Output = ()> + Send>>
        });

        self.tx
            .send(task)
            .await
            .map_err(|_| ApiError::internal("La cola de trabajos en segundo plano está cerrada"))
    }

    pub fn completed_count(&self) -> u64 {
        self.completed.load(Ordering::Relaxed)
    }
}

/// Estado persistente de un job en `_flowrust_jobs`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum PersistedJobStatus {
    Pending,
    Running,
    Completed,
    Failed,
}

impl PersistedJobStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Running => "running",
            Self::Completed => "completed",
            Self::Failed => "failed",
        }
    }
}

/// Registro persistido en base de datos para trabajos en segundo plano con reintentos.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct PersistedJob {
    pub id: String,
    pub job_name: String,
    pub payload_json: String,
    pub status: String,
    pub attempts: i32,
    pub max_attempts: i32,
    pub last_error: Option<String>,
}

/// Almacén persistente de trabajos sobre SeaORM (`_flowrust_jobs`).
#[derive(Clone)]
pub struct DatabaseJobStore {
    db: Arc<sea_orm::DatabaseConnection>,
}

impl DatabaseJobStore {
    pub fn new(db: Arc<sea_orm::DatabaseConnection>) -> Self {
        Self { db }
    }

    pub async fn ensure_table(&self) -> Result<(), ApiError> {
        use sea_orm::{ConnectionTrait, Statement};
        let backend = self.db.get_database_backend();
        let sql = "CREATE TABLE IF NOT EXISTS _flowrust_jobs (
            id VARCHAR(64) PRIMARY KEY,
            job_name VARCHAR(128) NOT NULL,
            payload_json TEXT NOT NULL,
            status VARCHAR(32) NOT NULL,
            attempts INTEGER NOT NULL DEFAULT 0,
            max_attempts INTEGER NOT NULL DEFAULT 3,
            last_error TEXT,
            created_at VARCHAR(64) NOT NULL
        )";
        self.db
            .execute(Statement::from_string(backend, sql))
            .await?;
        Ok(())
    }

    pub async fn enqueue(
        &self,
        job_name: &str,
        payload_json: &str,
        max_attempts: i32,
    ) -> Result<String, ApiError> {
        use sea_orm::{ConnectionTrait, Statement};
        let id = uuid::Uuid::new_v4().to_string();
        let now = chrono::Utc::now().to_rfc3339();
        let backend = self.db.get_database_backend();
        let sql = "INSERT INTO _flowrust_jobs (id, job_name, payload_json, status, attempts, max_attempts, created_at) VALUES ($1, $2, $3, 'pending', 0, $4, $5)";
        self.db
            .execute(Statement::from_sql_and_values(
                backend,
                sql,
                vec![
                    id.clone().into(),
                    job_name.into(),
                    payload_json.into(),
                    max_attempts.max(1).into(),
                    now.into(),
                ],
            ))
            .await?;
        Ok(id)
    }

    pub async fn claim_next(&self) -> Result<Option<PersistedJob>, ApiError> {
        use sea_orm::{ConnectionTrait, Statement};
        let backend = self.db.get_database_backend();
        let select_sql = "SELECT id, job_name, payload_json, status, attempts, max_attempts, last_error FROM _flowrust_jobs WHERE status = 'pending' ORDER BY created_at ASC LIMIT 1";
        let Some(row) = self
            .db
            .query_one(Statement::from_string(backend, select_sql))
            .await?
        else {
            return Ok(None);
        };

        let id: String = row.try_get("", "id")?;
        let job_name: String = row.try_get("", "job_name")?;
        let payload_json: String = row.try_get("", "payload_json")?;
        let attempts: i32 = row.try_get("", "attempts")?;
        let max_attempts: i32 = row.try_get("", "max_attempts")?;
        let last_error: Option<String> = row.try_get("", "last_error").ok();

        let next_attempts = attempts + 1;
        let update_sql = "UPDATE _flowrust_jobs SET status = 'running', attempts = $1 WHERE id = $2";
        self.db
            .execute(Statement::from_sql_and_values(
                backend,
                update_sql,
                vec![next_attempts.into(), id.clone().into()],
            ))
            .await?;

        Ok(Some(PersistedJob {
            id,
            job_name,
            payload_json,
            status: PersistedJobStatus::Running.as_str().to_string(),
            attempts: next_attempts,
            max_attempts,
            last_error,
        }))
    }

    pub async fn mark_completed(&self, id: &str) -> Result<(), ApiError> {
        use sea_orm::{ConnectionTrait, Statement};
        let backend = self.db.get_database_backend();
        let sql = "UPDATE _flowrust_jobs SET status = 'completed' WHERE id = $1";
        self.db
            .execute(Statement::from_sql_and_values(backend, sql, vec![id.into()]))
            .await?;
        Ok(())
    }

    pub async fn mark_failed(&self, id: &str, error_msg: &str) -> Result<PersistedJobStatus, ApiError> {
        use sea_orm::{ConnectionTrait, Statement};
        let backend = self.db.get_database_backend();
        let row = self
            .db
            .query_one(Statement::from_sql_and_values(
                backend,
                "SELECT attempts, max_attempts FROM _flowrust_jobs WHERE id = $1",
                vec![id.into()],
            ))
            .await?;
        let next_status = if let Some(r) = row {
            let attempts: i32 = r.try_get("", "attempts")?;
            let max_attempts: i32 = r.try_get("", "max_attempts")?;
            if attempts < max_attempts {
                PersistedJobStatus::Pending
            } else {
                PersistedJobStatus::Failed
            }
        } else {
            PersistedJobStatus::Failed
        };

        self.db
            .execute(Statement::from_sql_and_values(
                backend,
                "UPDATE _flowrust_jobs SET status = $1, last_error = $2 WHERE id = $3",
                vec![next_status.as_str().into(), error_msg.into(), id.into()],
            ))
            .await?;
        Ok(next_status)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::time::{Duration, sleep};

    struct SampleJob {
        counter: Arc<AtomicU64>,
    }

    #[async_trait]
    impl BackgroundJob for SampleJob {
        fn name(&self) -> &'static str {
            "sample_job"
        }

        async fn run(&self) -> Result<(), ApiError> {
            self.counter.fetch_add(1, Ordering::Relaxed);
            Ok(())
        }
    }

    #[tokio::test]
    async fn job_queue_executes_background_jobs() {
        let queue = JobQueue::new(16);
        let counter = Arc::new(AtomicU64::new(0));

        queue
            .enqueue(SampleJob {
                counter: Arc::clone(&counter),
            })
            .await
            .unwrap();

        let c2 = Arc::clone(&counter);
        queue
            .enqueue_fn("inline_job", move || async move {
                c2.fetch_add(1, Ordering::Relaxed);
                Ok(())
            })
            .await
            .unwrap();

        for _ in 0..20 {
            if queue.completed_count() >= 2 {
                break;
            }
            sleep(Duration::from_millis(10)).await;
        }

        assert_eq!(counter.load(Ordering::Relaxed), 2);
        assert_eq!(queue.completed_count(), 2);
    }

    #[tokio::test]
    async fn database_job_store_persists_retries_and_completes() {
        let db = Arc::new(sea_orm::Database::connect("sqlite::memory:").await.unwrap());
        let store = DatabaseJobStore::new(db);
        store.ensure_table().await.unwrap();

        let id = store.enqueue("send_email", "{\"to\":\"a@b.com\"}", 2).await.unwrap();
        let claimed1 = store.claim_next().await.unwrap().unwrap();
        assert_eq!(claimed1.id, id);
        assert_eq!(claimed1.attempts, 1);

        let status1 = store.mark_failed(&id, "smtp timeout").await.unwrap();
        assert_eq!(status1, PersistedJobStatus::Pending);

        let claimed2 = store.claim_next().await.unwrap().unwrap();
        assert_eq!(claimed2.attempts, 2);
        store.mark_completed(&id).await.unwrap();
        assert!(store.claim_next().await.unwrap().is_none());
    }
}
