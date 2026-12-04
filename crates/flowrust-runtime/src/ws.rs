use std::sync::Arc;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use tokio::sync::broadcast;

use crate::error::ApiError;

/// Mensaje tipado para salas bidireccionales en tiempo real (WebSockets / SSE).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RealtimeMessage {
    pub room: String,
    pub sender: String,
    pub payload: String,
}

/// Contrato de backend pub/sub para `RealtimeHub` (en memoria o distribuido con Redis).
#[async_trait]
pub trait RealtimeBackend: Send + Sync {
    async fn publish(&self, msg: RealtimeMessage) -> Result<usize, ApiError>;
    fn subscribe(&self) -> broadcast::Receiver<RealtimeMessage>;
}

/// Backend pub/sub en memoria basado en `tokio::sync::broadcast`.
#[derive(Clone)]
pub struct InMemoryRealtimeBackend {
    tx: broadcast::Sender<RealtimeMessage>,
}

impl InMemoryRealtimeBackend {
    pub fn new(capacity: usize) -> Self {
        let (tx, _) = broadcast::channel(capacity.max(16));
        Self { tx }
    }
}

#[async_trait]
impl RealtimeBackend for InMemoryRealtimeBackend {
    async fn publish(&self, msg: RealtimeMessage) -> Result<usize, ApiError> {
        self.tx
            .send(msg)
            .map_err(|_| ApiError::internal("No hay suscriptores activos en el RealtimeHub"))
    }

    fn subscribe(&self) -> broadcast::Receiver<RealtimeMessage> {
        self.tx.subscribe()
    }
}

/// Backend distribuido opcional sobre Redis Pub/Sub (`--features redis-pubsub`).
#[cfg(feature = "redis-pubsub")]
#[derive(Clone)]
pub struct RedisRealtimeBackend {
    client: redis::Client,
    channel: String,
    tx: broadcast::Sender<RealtimeMessage>,
}

#[cfg(feature = "redis-pubsub")]
impl RedisRealtimeBackend {
    pub fn connect(redis_url: &str, channel: impl Into<String>, capacity: usize) -> Result<Self, ApiError> {
        let client = redis::Client::open(redis_url)
            .map_err(|e| ApiError::internal(format!("Error conectando a Redis: {e}")))?;
        let (tx, _) = broadcast::channel(capacity.max(16));
        let backend = Self {
            client,
            channel: channel.into(),
            tx,
        };
        if tokio::runtime::Handle::try_current().is_ok() {
            backend.start_listener();
        }
        Ok(backend)
    }

    /// Inicia una tarea en segundo plano que escucha mensajes en Redis Pub/Sub
    /// y los reenvía al canal `broadcast` local para sincronización multi-nodo.
    pub fn start_listener(&self) {
        let client = self.client.clone();
        let channel = self.channel.clone();
        let tx = self.tx.clone();
        tokio::spawn(async move {
            use futures_util::StreamExt;
            loop {
                match client.get_async_pubsub().await {
                    Ok(mut pubsub) => {
                        if let Err(err) = pubsub.subscribe(&channel).await {
                            tracing::warn!(channel = %channel, error = %err, "redis_pubsub_subscribe_failed");
                            tokio::time::sleep(std::time::Duration::from_secs(2)).await;
                            continue;
                        }
                        let mut stream = pubsub.into_on_message();
                        while let Some(msg) = stream.next().await {
                            if let Ok(payload) = msg.get_payload::<String>()
                                && let Ok(rt_msg) = serde_json::from_str::<RealtimeMessage>(&payload)
                            {
                                let _ = tx.send(rt_msg);
                            }
                        }
                        tracing::warn!(channel = %channel, "redis_pubsub_stream_ended");
                    }
                    Err(err) => {
                        tracing::warn!(channel = %channel, error = %err, "redis_pubsub_connect_failed");
                    }
                }
                tokio::time::sleep(std::time::Duration::from_secs(2)).await;
            }
        });
    }
}

#[cfg(feature = "redis-pubsub")]
#[async_trait]
impl RealtimeBackend for RedisRealtimeBackend {
    async fn publish(&self, msg: RealtimeMessage) -> Result<usize, ApiError> {
        use redis::AsyncCommands;
        let mut conn = self
            .client
            .get_multiplexed_async_connection()
            .await
            .map_err(|e| ApiError::internal(format!("Error obteniendo conexión Redis: {e}")))?;
        let json = serde_json::to_string(&msg)
            .map_err(|e| ApiError::internal(format!("Error serializando RealtimeMessage: {e}")))?;
        let receivers: usize = conn
            .publish(&self.channel, json)
            .await
            .map_err(|e| ApiError::internal(format!("Error publicando en Redis Pub/Sub: {e}")))?;
        let _ = self.tx.send(msg);
        Ok(receivers)
    }

    fn subscribe(&self) -> broadcast::Receiver<RealtimeMessage> {
        self.tx.subscribe()
    }
}

/// Hub pub/sub para salas en tiempo real (en memoria por defecto o con backend distribuido).
#[derive(Clone)]
pub struct RealtimeHub {
    backend: Arc<dyn RealtimeBackend>,
    local_tx: Option<broadcast::Sender<RealtimeMessage>>,
}

impl RealtimeHub {
    pub fn new(capacity: usize) -> Self {
        let mem = InMemoryRealtimeBackend::new(capacity);
        let local_tx = Some(mem.tx.clone());
        Self {
            backend: Arc::new(mem),
            local_tx,
        }
    }

    pub fn with_backend(backend: Arc<dyn RealtimeBackend>) -> Self {
        Self {
            backend,
            local_tx: None,
        }
    }

    pub fn subscribe(&self) -> broadcast::Receiver<RealtimeMessage> {
        self.backend.subscribe()
    }

    pub fn publish(&self, msg: RealtimeMessage) -> Result<usize, ApiError> {
        if let Some(tx) = &self.local_tx {
            tx.send(msg)
                .map_err(|_| ApiError::internal("No hay suscriptores activos en el RealtimeHub"))
        } else {
            Err(ApiError::internal(
                "Para backends distribuidos use publish_async(...).await",
            ))
        }
    }

    pub async fn publish_async(&self, msg: RealtimeMessage) -> Result<usize, ApiError> {
        self.backend.publish(msg).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn realtime_hub_broadcasts_to_multiple_subscribers() {
        let hub = RealtimeHub::new(32);
        let mut rx1 = hub.subscribe();
        let mut rx2 = hub.subscribe();

        let msg = RealtimeMessage {
            room: "tasks:1".to_string(),
            sender: "user:42".to_string(),
            payload: "updated".to_string(),
        };

        let receivers = hub.publish(msg.clone()).unwrap();
        assert_eq!(receivers, 2);
        assert_eq!(rx1.recv().await.unwrap(), msg);
        assert_eq!(rx2.recv().await.unwrap(), msg);
    }
}
