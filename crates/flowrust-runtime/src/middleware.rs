use std::{
    collections::HashMap,
    sync::Arc,
    time::{Duration, Instant},
};

use axum::{
    extract::{Request, State},
    http::{HeaderValue, Method},
    middleware::Next,
    response::{IntoResponse, Response},
};
use tokio::sync::Mutex;
use tower_http::cors::{AllowOrigin, Any, CorsLayer};

use crate::error::ApiError;

/// Rate limiter en memoria por ventana fija (clave por IP/cliente).
#[derive(Clone)]
pub struct RateLimiter {
    max_requests: u32,
    window: Duration,
    buckets: Arc<Mutex<HashMap<String, (u32, Instant)>>>,
}

impl RateLimiter {
    pub fn new(max_requests: u32, window_secs: u64) -> Self {
        Self {
            max_requests: max_requests.max(1),
            window: Duration::from_secs(window_secs.max(1)),
            buckets: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    pub async fn check(&self, key: &str) -> Result<(), ApiError> {
        let mut guard = self.buckets.lock().await;
        let now = Instant::now();
        let entry = guard.entry(key.to_string()).or_insert((0, now));

        if now.duration_since(entry.1) >= self.window {
            *entry = (1, now);
            return Ok(());
        }

        if entry.0 >= self.max_requests {
            return Err(ApiError::too_many_requests(
                "Rate limit exceeded, please retry later",
            ));
        }

        entry.0 += 1;
        Ok(())
    }
}

/// Middleware de Axum que aplica `RateLimiter` usando `x-forwarded-for` o clave por defecto.
pub async fn rate_limit_middleware(
    State(limiter): State<RateLimiter>,
    req: Request,
    next: Next,
) -> Response {
    let client_key = req
        .headers()
        .get("x-forwarded-for")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.split(',').next())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("global")
        .to_string();

    if let Err(err) = limiter.check(&client_key).await {
        return err.into_response();
    }

    next.run(req).await
}

/// Construye un `CorsLayer` seguro a partir de una lista explícita de orígenes permitidos.
pub fn build_cors_layer(origins: &[String]) -> CorsLayer {
    let layer = CorsLayer::new()
        .allow_methods([
            Method::GET,
            Method::POST,
            Method::PUT,
            Method::PATCH,
            Method::DELETE,
            Method::OPTIONS,
        ])
        .allow_headers(Any);

    if origins.iter().any(|o| o.trim() == "*") {
        return layer.allow_origin(AllowOrigin::any());
    }

    let parsed: Vec<HeaderValue> = origins
        .iter()
        .filter_map(|o| HeaderValue::from_str(o).ok())
        .collect();

    if parsed.is_empty() {
        layer
    } else {
        layer.allow_origin(AllowOrigin::list(parsed))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{Router, body::Body, http::StatusCode, middleware, routing::get};
    use tower::ServiceExt;
    use tower_http::request_id::{MakeRequestUuid, PropagateRequestIdLayer, SetRequestIdLayer};

    async fn ok_handler() -> &'static str {
        "ok"
    }

    #[tokio::test]
    async fn rate_limiter_and_request_id_middlewares_work() {
        let limiter = RateLimiter::new(2, 60);
        let app = Router::new()
            .route("/ping", get(ok_handler))
            .layer(middleware::from_fn_with_state(
                limiter,
                rate_limit_middleware,
            ))
            .layer(PropagateRequestIdLayer::x_request_id())
            .layer(SetRequestIdLayer::x_request_id(MakeRequestUuid));

        for _ in 0..2 {
            let res = app
                .clone()
                .oneshot(Request::builder().uri("/ping").body(Body::empty()).unwrap())
                .await
                .unwrap();
            assert_eq!(res.status(), StatusCode::OK);
            assert!(res.headers().contains_key("x-request-id"));
        }

        // 3ra petición supera el límite -> 429 Too Many Requests
        let res_limited = app
            .oneshot(Request::builder().uri("/ping").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(res_limited.status(), StatusCode::TOO_MANY_REQUESTS);
    }

    #[tokio::test]
    async fn cors_layer_handles_preflight_with_put_and_headers() {
        let cors = build_cors_layer(&["http://localhost:8100".to_string()]);
        let app = Router::new().route("/login", get(ok_handler)).layer(cors);

        let req = Request::builder()
            .method(Method::OPTIONS)
            .uri("/login")
            .header("Origin", "http://localhost:8100")
            .header("Access-Control-Request-Method", "POST")
            .header("Access-Control-Request-Headers", "content-type, authorization")
            .body(Body::empty())
            .unwrap();

        let res = app.oneshot(req).await.unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        assert_eq!(
            res.headers().get("access-control-allow-origin").unwrap(),
            "http://localhost:8100"
        );
        assert!(res.headers().contains_key("access-control-allow-headers"));
    }
}
