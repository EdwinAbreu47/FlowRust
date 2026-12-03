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
}
