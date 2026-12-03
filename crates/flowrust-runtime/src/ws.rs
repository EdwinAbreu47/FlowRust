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

/// Hub pub/sub en memoria basado en `tokio::sync::broadcast` para salas en tiempo real.
#[derive(Clone)]
pub struct RealtimeHub {
    tx: broadcast::Sender<RealtimeMessage>,
}

impl RealtimeHub {
    pub fn new(capacity: usize) -> Self {
        let (tx, _) = broadcast::channel(capacity.max(16));
        Self { tx }
    }

    pub fn subscribe(&self) -> broadcast::Receiver<RealtimeMessage> {
        self.tx.subscribe()
    }

    pub fn publish(&self, msg: RealtimeMessage) -> Result<usize, ApiError> {
        self.tx
            .send(msg)
            .map_err(|_| ApiError::internal("No hay suscriptores activos en el RealtimeHub"))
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
