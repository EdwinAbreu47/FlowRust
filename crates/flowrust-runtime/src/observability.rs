use std::{sync::Arc, time::Instant};

use axum::{
    Json, Router,
    extract::Request,
    http::StatusCode,
    middleware::Next,
    response::{IntoResponse, Response},
    routing::get,
};
use sea_orm::DatabaseConnection;
use serde_json::json;

/// Middleware de Axum que registra cada petición HTTP con latencia, status y `x-request-id`.
pub async fn request_logging_middleware(req: Request, next: Next) -> Response {
    let method = req.method().clone();
    let path = req.uri().path().to_string();
    let request_id = req
        .headers()
        .get("x-request-id")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("-")
        .to_string();

    let start = Instant::now();
    let response = next.run(req).await;
    let latency_ms = start.elapsed().as_millis();
    let status = response.status().as_u16();

    tracing::info!(
        target: "flowrust::http",
        request_id = %request_id,
        method = %method,
        path = %path,
        status = status,
        latency_ms = latency_ms,
        "http_request"
    );

    response
}

/// Endpoints estándar de observabilidad:
/// - `GET /health/live` -> `200 OK`
/// - `GET /health/ready` -> `200 OK` si `db.ping()` responde, `503 Service Unavailable` si falla.
pub fn health_router<S>(db: Arc<DatabaseConnection>) -> Router<S>
where
    S: Clone + Send + Sync + 'static,
{
    Router::new()
        .route(
            "/health/live",
            get(|| async { (StatusCode::OK, Json(json!({ "status": "alive" }))) }),
        )
        .route(
            "/health/ready",
            get(move || {
                let db = Arc::clone(&db);
                async move {
                    match db.ping().await {
                        Ok(()) => (
                            StatusCode::OK,
                            Json(json!({ "status": "ready", "database": "ok" })),
                        )
                            .into_response(),
                        Err(err) => (
                            StatusCode::SERVICE_UNAVAILABLE,
                            Json(json!({
                                "status": "unavailable",
                                "database": err.to_string(),
                            })),
                        )
                            .into_response(),
                    }
                }
            }),
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{body::Body, middleware};
    use sea_orm::Database;
    use tower::ServiceExt;

    #[tokio::test]
    async fn health_endpoints_and_logging_middleware_work() {
        let db = Arc::new(Database::connect("sqlite::memory:").await.unwrap());
        let app: Router<()> = health_router(db)
            .layer(middleware::from_fn(request_logging_middleware));

        let live = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/health/live")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(live.status(), StatusCode::OK);

        let ready = app
            .oneshot(
                Request::builder()
                    .uri("/health/ready")
                    .header("x-request-id", "req-test-123")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(ready.status(), StatusCode::OK);
    }
}
