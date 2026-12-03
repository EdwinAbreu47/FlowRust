use axum::{
    Json,
    extract::{FromRequest, Request},
};
use serde::de::DeserializeOwned;

use crate::error::ApiError;

/// Trait que deben implementar los DTOs de entrada para validación declarativa o manual.
pub trait Validatable {
    fn validate(&self) -> Result<(), ApiError> {
        Ok(())
    }
}

/// Extractor de Axum que deserializa JSON y ejecuta `T::validate()`.
/// Si falla el parseo JSON retorna `400 Bad Request`; si falla la validación retorna `422 Unprocessable Entity`.
pub struct ValidatedJson<T>(pub T);

impl<S, T> FromRequest<S> for ValidatedJson<T>
where
    S: Send + Sync,
    T: DeserializeOwned + Validatable,
{
    type Rejection = ApiError;

    async fn from_request(req: Request, state: &S) -> Result<Self, Self::Rejection> {
        let Json(value) = Json::<T>::from_request(req, state)
            .await
            .map_err(|err| ApiError::bad_request(format!("JSON inválido: {err}")))?;

        value.validate()?;
        Ok(Self(value))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::ApiErrorBody;
    use axum::{
        Router,
        body::Body,
        http::{Request as HttpRequest, StatusCode, header::CONTENT_TYPE},
        routing::post,
    };
    use http_body_util::BodyExt;
    use serde::Deserialize;
    use tower::ServiceExt;

    #[derive(Deserialize)]
    struct SampleDto {
        title: String,
    }

    impl Validatable for SampleDto {
        fn validate(&self) -> Result<(), ApiError> {
            if self.title.trim().len() < 3 {
                return Err(ApiError::validation(
                    "title",
                    "Must be at least 3 characters",
                ));
            }
            Ok(())
        }
    }

    async fn echo_handler(ValidatedJson(dto): ValidatedJson<SampleDto>) -> (StatusCode, String) {
        (StatusCode::OK, dto.title)
    }

    #[tokio::test]
    async fn validated_json_returns_400_422_and_200() {
        let app = Router::new().route("/items", post(echo_handler));

        // 1. JSON malformado -> 400
        let req_bad = HttpRequest::builder()
            .method("POST")
            .uri("/items")
            .header(CONTENT_TYPE, "application/json")
            .body(Body::from("{bad"))
            .unwrap();
        let res_bad = app.clone().oneshot(req_bad).await.unwrap();
        assert_eq!(res_bad.status(), StatusCode::BAD_REQUEST);

        // 2. Validación fallida -> 422
        let req_invalid = HttpRequest::builder()
            .method("POST")
            .uri("/items")
            .header(CONTENT_TYPE, "application/json")
            .body(Body::from(r#"{"title":"ab"}"#))
            .unwrap();
        let res_invalid = app.clone().oneshot(req_invalid).await.unwrap();
        assert_eq!(res_invalid.status(), StatusCode::UNPROCESSABLE_ENTITY);
        let bytes = res_invalid.into_body().collect().await.unwrap().to_bytes();
        let body: ApiErrorBody = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(body.codigo, "VALIDATION_ERROR");

        // 3. DTO válido -> 200
        let req_ok = HttpRequest::builder()
            .method("POST")
            .uri("/items")
            .header(CONTENT_TYPE, "application/json")
            .body(Body::from(r#"{"title":"FlowRust"}"#))
            .unwrap();
        let res_ok = app.oneshot(req_ok).await.unwrap();
        assert_eq!(res_ok.status(), StatusCode::OK);
    }

    #[derive(Deserialize)]
    struct FluentSampleDto {
        email: String,
        password: String,
    }

    impl Validatable for FluentSampleDto {
        fn validate(&self) -> Result<(), ApiError> {
            let mut v = crate::fluent_validation::FluentValidator::new();
            v.rule_for("email", &self.email).not_empty().email();
            v.rule_for("password", &self.password).min_len(8);
            v.finish()
        }
    }

    async fn fluent_handler(
        ValidatedJson(dto): ValidatedJson<FluentSampleDto>,
    ) -> (StatusCode, String) {
        (StatusCode::OK, dto.email)
    }

    #[tokio::test]
    async fn fluent_validator_accumulates_all_errors_over_http() {
        let app = Router::new().route("/fluent", post(fluent_handler));
        let req = HttpRequest::builder()
            .method("POST")
            .uri("/fluent")
            .header(CONTENT_TYPE, "application/json")
            .body(Body::from(r#"{"email":"bad","password":"123"}"#))
            .unwrap();
        let res = app.oneshot(req).await.unwrap();
        assert_eq!(res.status(), StatusCode::UNPROCESSABLE_ENTITY);
        let bytes = res.into_body().collect().await.unwrap().to_bytes();
        let body: ApiErrorBody = serde_json::from_slice(&bytes).unwrap();
        let errores = body.detalles.unwrap()["errores"].as_array().unwrap().clone();
        assert_eq!(errores.len(), 2);
    }
}
