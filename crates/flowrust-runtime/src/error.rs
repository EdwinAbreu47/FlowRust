use axum::{
    Json,
    http::StatusCode,
    response::{IntoResponse, Response},
};

/// Alias ergonómico para respuestas JSON exitosas con `ApiError`.
pub type ApiResult<T> = Result<Json<T>, ApiError>;

/// Alias ergonómico para respuestas `201 Created` con cuerpo JSON.
pub type ApiCreated<T> = Result<(StatusCode, Json<T>), ApiError>;

/// Helper ergonómico equivalente a `Ok(Json(data))`.
pub fn ok<T>(data: T) -> ApiResult<T> {
    Ok(Json(data))
}

/// Helper ergonómico equivalente a `Ok((StatusCode::CREATED, Json(data)))`.
pub fn created<T>(data: T) -> ApiCreated<T> {
    Ok((StatusCode::CREATED, Json(data)))
}

/// Helper ergonómico equivalente a `Ok(StatusCode::NO_CONTENT)`.
pub fn no_content() -> Result<StatusCode, ApiError> {
    Ok(StatusCode::NO_CONTENT)
}
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use thiserror::Error;

/// Error HTTP unificado de FlowRust.
/// Todas las variantes se serializan como JSON con `{ codigo, mensaje, detalles }`.
#[derive(Debug, Error)]
pub enum ApiError {
    #[error("Petición inválida: {mensaje}")]
    BadRequest {
        codigo: String,
        mensaje: String,
        detalles: Option<Value>,
    },

    #[error("No autenticado: {mensaje}")]
    Unauthorized { mensaje: String },

    #[error("Acceso denegado: {mensaje}")]
    Forbidden { mensaje: String },

    #[error("Recurso no encontrado: {mensaje}")]
    NotFound { mensaje: String },

    #[error("Conflicto: {mensaje}")]
    Conflict { mensaje: String },

    #[error("Error de validación: {mensaje}")]
    Validation {
        mensaje: String,
        detalles: Option<Value>,
    },

    #[error("Demasiadas peticiones: {mensaje}")]
    TooManyRequests { mensaje: String },

    #[error("Error interno del servidor")]
    Internal { mensaje: String },
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ValidationFailure {
    pub campo: String,
    pub codigo: String,
    pub mensaje: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct ApiErrorBody {
    pub codigo: String,
    pub mensaje: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detalles: Option<Value>,
}

impl ApiError {
    pub fn bad_request(mensaje: impl Into<String>) -> Self {
        Self::BadRequest {
            codigo: "BAD_REQUEST".to_string(),
            mensaje: mensaje.into(),
            detalles: None,
        }
    }

    pub fn unauthorized(mensaje: impl Into<String>) -> Self {
        Self::Unauthorized {
            mensaje: mensaje.into(),
        }
    }

    pub fn forbidden(mensaje: impl Into<String>) -> Self {
        Self::Forbidden {
            mensaje: mensaje.into(),
        }
    }

    pub fn not_found(mensaje: impl Into<String>) -> Self {
        Self::NotFound {
            mensaje: mensaje.into(),
        }
    }

    pub fn conflict(mensaje: impl Into<String>) -> Self {
        Self::Conflict {
            mensaje: mensaje.into(),
        }
    }

    pub fn validation(campo: impl Into<String>, motivo: impl Into<String>) -> Self {
        Self::Validation {
            mensaje: "Error de validación en los datos enviados".to_string(),
            detalles: Some(json!({
                "campo": campo.into(),
                "motivo": motivo.into(),
            })),
        }
    }

    pub fn validation_errors(errores: Vec<ValidationFailure>) -> Self {
        Self::Validation {
            mensaje: "Error de validación en los datos enviados".to_string(),
            detalles: Some(json!({
                "errores": errores,
            })),
        }
    }

    pub fn too_many_requests(mensaje: impl Into<String>) -> Self {
        Self::TooManyRequests {
            mensaje: mensaje.into(),
        }
    }

    pub fn internal(mensaje: impl Into<String>) -> Self {
        Self::Internal {
            mensaje: mensaje.into(),
        }
    }

    pub fn status_code(&self) -> StatusCode {
        match self {
            Self::BadRequest { .. } => StatusCode::BAD_REQUEST,
            Self::Unauthorized { .. } => StatusCode::UNAUTHORIZED,
            Self::Forbidden { .. } => StatusCode::FORBIDDEN,
            Self::NotFound { .. } => StatusCode::NOT_FOUND,
            Self::Conflict { .. } => StatusCode::CONFLICT,
            Self::Validation { .. } => StatusCode::UNPROCESSABLE_ENTITY,
            Self::TooManyRequests { .. } => StatusCode::TOO_MANY_REQUESTS,
            Self::Internal { .. } => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }

    pub fn to_body(&self) -> ApiErrorBody {
        match self {
            Self::BadRequest {
                codigo,
                mensaje,
                detalles,
            } => ApiErrorBody {
                codigo: codigo.clone(),
                mensaje: mensaje.clone(),
                detalles: detalles.clone(),
            },
            Self::Unauthorized { mensaje } => ApiErrorBody {
                codigo: "UNAUTHORIZED".to_string(),
                mensaje: mensaje.clone(),
                detalles: None,
            },
            Self::Forbidden { mensaje } => ApiErrorBody {
                codigo: "FORBIDDEN".to_string(),
                mensaje: mensaje.clone(),
                detalles: None,
            },
            Self::NotFound { mensaje } => ApiErrorBody {
                codigo: "NOT_FOUND".to_string(),
                mensaje: mensaje.clone(),
                detalles: None,
            },
            Self::Conflict { mensaje } => ApiErrorBody {
                codigo: "CONFLICT".to_string(),
                mensaje: mensaje.clone(),
                detalles: None,
            },
            Self::Validation { mensaje, detalles } => ApiErrorBody {
                codigo: "VALIDATION_ERROR".to_string(),
                mensaje: mensaje.clone(),
                detalles: detalles.clone(),
            },
            Self::TooManyRequests { mensaje } => ApiErrorBody {
                codigo: "RATE_LIMIT_EXCEEDED".to_string(),
                mensaje: mensaje.clone(),
                detalles: None,
            },
            Self::Internal { .. } => ApiErrorBody {
                codigo: "INTERNAL_ERROR".to_string(),
                mensaje: "Error interno del servidor".to_string(),
                detalles: None,
            },
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        if let Self::Internal { ref mensaje } = self {
            eprintln!("[flowrust error] {mensaje}");
            tracing::error!(error = %mensaje, "Error interno del servidor");
        }
        let status = self.status_code();
        let body = self.to_body();
        (status, Json(body)).into_response()
    }
}

impl From<sea_orm::DbErr> for ApiError {
    fn from(err: sea_orm::DbErr) -> Self {
        match err {
            sea_orm::DbErr::RecordNotFound(msg) => Self::not_found(msg),
            other => {
                let raw = other.to_string();
                let lower = raw.to_ascii_lowercase();
                if lower.contains("unique constraint failed")
                    || lower.contains("duplicate key value violates unique constraint")
                    || lower.contains("duplicate entry")
                {
                    Self::conflict("El registro ya existe o viola una restricción única")
                } else {
                    Self::internal(raw)
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use http_body_util::BodyExt;

    #[tokio::test]
    async fn api_error_validation_serializes_consistently() {
        let err = ApiError::validation("title", "Debe tener al menos 3 caracteres");
        let response = err.into_response();
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);

        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        let body: ApiErrorBody = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(body.codigo, "VALIDATION_ERROR");
        assert_eq!(body.detalles.unwrap()["campo"], "title");
    }

    #[test]
    fn internal_error_hides_sensitive_details() {
        let err = ApiError::internal("password=secret_db_crash");
        let body = err.to_body();
        assert_eq!(body.codigo, "INTERNAL_ERROR");
        assert_eq!(body.mensaje, "Error interno del servidor");
        assert!(body.detalles.is_none());
    }

    #[test]
    fn db_err_unique_constraint_maps_to_conflict() {
        let db_err = sea_orm::DbErr::Custom("UNIQUE constraint failed: users.email".to_string());
        let api_err = ApiError::from(db_err);
        assert_eq!(api_err.status_code(), StatusCode::CONFLICT);
        assert_eq!(api_err.to_body().codigo, "CONFLICT");
    }
}
