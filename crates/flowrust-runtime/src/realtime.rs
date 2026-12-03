use std::{
    convert::Infallible,
    pin::Pin,
    task::{Context, Poll},
    time::Duration,
};

use axum::response::sse::{Event, KeepAlive, Sse};
use futures_core::Stream;
use tokio::sync::mpsc;

use crate::error::ApiError;

/// Emisor de eventos en tiempo real hacia un stream Server-Sent Events (SSE).
#[derive(Clone)]
pub struct SseSender {
    tx: mpsc::Sender<(String, String)>,
}

impl SseSender {
    pub async fn send_event(
        &self,
        event_name: impl Into<String>,
        data: impl Into<String>,
    ) -> Result<(), ApiError> {
        self.tx
            .send((event_name.into(), data.into()))
            .await
            .map_err(|_| ApiError::internal("Canal SSE cerrado"))
    }
}

/// Stream compatible con `axum::response::sse::Sse`.
pub struct SseChannel {
    rx: mpsc::Receiver<(String, String)>,
}

impl SseChannel {
    pub fn channel(capacity: usize) -> (SseSender, Self) {
        let (tx, rx) = mpsc::channel(capacity.max(1));
        (SseSender { tx }, Self { rx })
    }

    pub fn into_sse(self) -> Sse<impl Stream<Item = Result<Event, Infallible>>> {
        Sse::new(self).keep_alive(
            KeepAlive::new()
                .interval(Duration::from_secs(15))
                .text("keep-alive"),
        )
    }
}

impl Stream for SseChannel {
    type Item = Result<Event, Infallible>;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        match Pin::new(&mut self.rx).poll_recv(cx) {
            Poll::Ready(Some((name, data))) => {
                Poll::Ready(Some(Ok(Event::default().event(name).data(data))))
            }
            Poll::Ready(None) => Poll::Ready(None),
            Poll::Pending => Poll::Pending,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{Router, body::Body, http::{Request, StatusCode}, routing::get};
    use tower::ServiceExt;

    async fn events_handler() -> axum::response::Response {
        use axum::response::IntoResponse;
        let (tx, rx) = SseChannel::channel(4);
        let _ = tx.send_event("task_created", r#"{"id":1}"#).await;
        drop(tx);
        rx.into_sse().into_response()
    }

    #[tokio::test]
    async fn sse_channel_serves_event_stream_response() {
        let app: Router<()> = Router::new().route("/events", get(events_handler));
        let res = app
            .oneshot(
                Request::builder()
                    .uri("/events")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(res.status(), StatusCode::OK);
        let ct = res.headers().get("content-type").unwrap().to_str().unwrap();
        assert!(ct.contains("text/event-stream"));
    }
}
