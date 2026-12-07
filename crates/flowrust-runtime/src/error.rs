use axum::{
    Json,
    http::StatusCode,
    response::{IntoResponse, Response},
};

/// Envoltorio estándar de respuesta JSON exitosa en FlowRust.
/// Cuando `T` es una respuesta paginada `Page<U>`, serializa `data` directamente
/// como el arreglo de elementos y coloca `total`, `page`, `per_page` y `total_pages`
/// en la raíz junto a `success` y `message`.
#[derive(Debug, Clone, Deserialize)]
pub struct ApiResponse<T> {
    pub success: bool,
    pub message: String,
    pub data: T,
}

impl<T: Serialize> Serialize for ApiResponse<T> {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeMap;

        let data_val = serde_json::to_value(&self.data).map_err(serde::ser::Error::custom)?;
        if let Value::Object(ref map) = data_val
            && map.len() == 5
            && let (
                Some(items @ Value::Array(_)),
                Some(total),
                Some(page),
                Some(per_page),
                Some(total_pages),
            ) = (
                map.get("items"),
                map.get("total"),
                map.get("page"),
                map.get("per_page"),
                map.get("total_pages"),
            )
        {
            let mut m = serializer.serialize_map(Some(7))?;
            m.serialize_entry("success", &self.success)?;
            m.serialize_entry("message", &self.message)?;
            m.serialize_entry("data", items)?;
            m.serialize_entry("total", total)?;
            m.serialize_entry("page", page)?;
            m.serialize_entry("per_page", per_page)?;
            m.serialize_entry("total_pages", total_pages)?;
            return m.end();
        }

        let mut m = serializer.serialize_map(Some(3))?;
        m.serialize_entry("success", &self.success)?;
        m.serialize_entry("message", &self.message)?;
        m.serialize_entry("data", &data_val)?;
        m.end()
    }
}

/// Alias ergonómico para respuestas JSON exitosas con plantilla `{ success, message, data }`.
pub type ApiResult<T> = Result<Json<ApiResponse<T>>, ApiError>;

/// Alias ergonómico para respuestas `201 Created` con plantilla `{ success, message, data }`.
pub type ApiCreated<T> = Result<(StatusCode, Json<ApiResponse<T>>), ApiError>;

/// Alias para respuestas JSON directas sin envoltorio `ApiResponse`.
pub type RawApiResult<T> = Result<Json<T>, ApiError>;

/// Alias para respuestas `201 Created` directas sin envoltorio `ApiResponse`.
pub type RawApiCreated<T> = Result<(StatusCode, Json<T>), ApiError>;

/// Helper ergonómico que envuelve `data` en `{ success: true, message: "OK", data }`.
pub fn ok<T>(data: T) -> ApiResult<T> {
    Ok(Json(ApiResponse {
        success: true,
        message: "OK".to_string(),
        data,
    }))
}

/// Helper ergonómico con mensaje personalizado `{ success: true, message, data }`.
pub fn ok_msg<T>(data: T, message: impl Into<String>) -> ApiResult<T> {
    Ok(Json(ApiResponse {
        success: true,
        message: message.into(),
        data,
    }))
}

/// Helper ergonómico para `201 Created` con `{ success: true, message: "Creado exitosamente", data }`.
pub fn created<T>(data: T) -> ApiCreated<T> {
    Ok((
        StatusCode::CREATED,
        Json(ApiResponse {
            success: true,
            message: "Creado exitosamente".to_string(),
            data,
        }),
    ))
}

/// Helper ergonómico para `201 Created` con mensaje personalizado.
pub fn created_msg<T>(data: T, message: impl Into<String>) -> ApiCreated<T> {
    Ok((
        StatusCode::CREATED,
        Json(ApiResponse {
            success: true,
            message: message.into(),
            data,
        }),
    ))
}

/// Helper para respuestas JSON directas `200 OK` sin envoltorio `ApiResponse`.
pub fn raw_ok<T>(data: T) -> RawApiResult<T> {
    Ok(Json(data))
}

/// Helper para respuestas JSON directas `201 Created` sin envoltorio `ApiResponse`.
pub fn raw_created<T>(data: T) -> RawApiCreated<T> {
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
    pub success: bool,
    pub codigo: String,
    pub message: String,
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
                success: false,
                codigo: codigo.clone(),
                message: mensaje.clone(),
                mensaje: mensaje.clone(),
                detalles: detalles.clone(),
            },
            Self::Unauthorized { mensaje } => ApiErrorBody {
                success: false,
                codigo: "UNAUTHORIZED".to_string(),
                message: mensaje.clone(),
                mensaje: mensaje.clone(),
                detalles: None,
            },
            Self::Forbidden { mensaje } => ApiErrorBody {
                success: false,
                codigo: "FORBIDDEN".to_string(),
                message: mensaje.clone(),
                mensaje: mensaje.clone(),
                detalles: None,
            },
            Self::NotFound { mensaje } => ApiErrorBody {
                success: false,
                codigo: "NOT_FOUND".to_string(),
                message: mensaje.clone(),
                mensaje: mensaje.clone(),
                detalles: None,
            },
            Self::Conflict { mensaje } => ApiErrorBody {
                success: false,
                codigo: "CONFLICT".to_string(),
                message: mensaje.clone(),
                mensaje: mensaje.clone(),
                detalles: None,
            },
            Self::Validation { mensaje, detalles } => ApiErrorBody {
                success: false,
                codigo: "VALIDATION_ERROR".to_string(),
                message: mensaje.clone(),
                mensaje: mensaje.clone(),
                detalles: detalles.clone(),
            },
            Self::TooManyRequests { mensaje } => ApiErrorBody {
                success: false,
                codigo: "RATE_LIMIT_EXCEEDED".to_string(),
                message: mensaje.clone(),
                mensaje: mensaje.clone(),
                detalles: None,
            },
            Self::Internal { .. } => ApiErrorBody {
                success: false,
                codigo: "INTERNAL_ERROR".to_string(),
                message: "Error interno del servidor".to_string(),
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
        let body = api_err.to_body();
        assert!(!body.success);
        assert_eq!(body.codigo, "CONFLICT");
        assert_eq!(body.message, body.mensaje);
    }

    #[tokio::test]
    async fn ok_and_created_wrap_with_success_and_message() {
        let Json(res) = ok("hola").unwrap();
        assert!(res.success);
        assert_eq!(res.message, "OK");
        assert_eq!(res.data, "hola");

        let Json(res_msg) = ok_msg(42, "Consulta exitosa").unwrap();
        assert!(res_msg.success);
        assert_eq!(res_msg.message, "Consulta exitosa");
        assert_eq!(res_msg.data, 42);

        let (status, Json(res_created)) = created_msg("nuevo", "Recurso creado").unwrap();
        assert_eq!(status, StatusCode::CREATED);
        assert!(res_created.success);
        assert_eq!(res_created.message, "Recurso creado");
        assert_eq!(res_created.data, "nuevo");
    }

    #[test]
    fn api_response_flattens_page_without_items_nesting() {
        let page = crate::pagination::Page::new(vec!["a", "b"], 10, 2, 2);
        let Json(res) = ok(page).unwrap();
        let json_val = serde_json::to_value(&res).unwrap();
        assert_eq!(json_val["success"], true);
        assert_eq!(json_val["message"], "OK");
        assert_eq!(json_val["data"], json!(["a", "b"]));
        assert_eq!(json_val["total"], 10);
        assert_eq!(json_val["page"], 2);
        assert_eq!(json_val["per_page"], 2);
        assert_eq!(json_val["total_pages"], 5);
        assert!(json_val.get("items").is_none());
    }
}
