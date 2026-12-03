use axum::{
    Router,
    http::{StatusCode, header::CONTENT_TYPE},
    response::{Html, IntoResponse},
    routing::get,
};

/// Crea un sub-router de Axum con `/openapi.json`, `/docs` (Scalar UI) y `/swagger` (Swagger UI).
pub fn openapi_router<S>(spec_json: &'static str) -> Router<S>
where
    S: Clone + Send + Sync + 'static,
{
    Router::new()
        .route(
            "/openapi.json",
            get(move || async move {
                (
                    StatusCode::OK,
                    [(CONTENT_TYPE, "application/json; charset=utf-8")],
                    spec_json,
                )
                    .into_response()
            }),
        )
        .route(
            "/docs",
            get(|| async {
                Html(
                    r#"<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="UTF-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1.0" />
  <title>FlowRust API Reference — Scalar</title>
</head>
<body>
  <script id="api-reference" data-url="/openapi.json" data-configuration='{"theme":"kepler"}'></script>
  <script src="https://cdn.jsdelivr.net/npm/@scalar/api-reference"></script>
</body>
</html>"#,
                )
            }),
        )
        .route(
            "/swagger",
            get(|| async {
                Html(
                    r#"<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="UTF-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1.0" />
  <title>FlowRust API Docs (Swagger UI)</title>
  <link rel="stylesheet" href="https://unpkg.com/swagger-ui-dist@5/swagger-ui.css" />
</head>
<body>
  <div id="swagger-ui"></div>
  <script src="https://unpkg.com/swagger-ui-dist@5/swagger-ui-bundle.js"></script>
  <script>
    window.onload = () => {
      SwaggerUIBundle({ url: '/openapi.json', dom_id: '#swagger-ui' });
    };
  </script>
</body>
</html>"#,
                )
            }),
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::http::Request;
    use tower::ServiceExt;

    #[tokio::test]
    async fn serves_openapi_json_and_scalar_and_swagger_docs() {
        let app: Router<()> = openapi_router(r#"{"openapi":"3.1.0"}"#);

        let res_spec = app
            .clone()
            .oneshot(Request::builder().uri("/openapi.json").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(res_spec.status(), StatusCode::OK);

        let res_docs = app
            .clone()
            .oneshot(Request::builder().uri("/docs").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(res_docs.status(), StatusCode::OK);

        let res_swagger = app
            .oneshot(Request::builder().uri("/swagger").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(res_swagger.status(), StatusCode::OK);
    }
}
