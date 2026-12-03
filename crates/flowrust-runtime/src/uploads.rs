use axum::{
    body::{Bytes, to_bytes},
    extract::{FromRequest, Request},
    http::header::CONTENT_TYPE,
};

use crate::error::ApiError;

/// Configuración para validación de subida de archivos.
#[derive(Debug, Clone)]
pub struct UploadConfig {
    pub max_bytes: usize,
    pub allowed_content_types: Vec<String>,
}

impl Default for UploadConfig {
    fn default() -> Self {
        Self {
            max_bytes: 10 * 1024 * 1024, // 10 MiB
            allowed_content_types: Vec::new(),
        }
    }
}

/// Extractor de Axum para cuerpos binarios o `multipart/form-data` con límite de tamaño.
#[derive(Debug, Clone)]
pub struct UploadedPayload {
    pub content_type: String,
    pub bytes: Bytes,
}

impl UploadedPayload {
    pub fn multipart_parts(&self) -> Result<Vec<MultipartPart>, ApiError> {
        parse_multipart_parts(&self.content_type, &self.bytes)
    }
}

impl<S> FromRequest<S> for UploadedPayload
where
    S: Send + Sync + AsRef<UploadConfig>,
{
    type Rejection = ApiError;

    async fn from_request(req: Request, state: &S) -> Result<Self, Self::Rejection> {
        let cfg = state.as_ref();
        let content_type = req
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("application/octet-stream")
            .to_string();

        if !cfg.allowed_content_types.is_empty()
            && !cfg
                .allowed_content_types
                .iter()
                .any(|allowed| content_type.starts_with(allowed))
        {
            return Err(ApiError::bad_request(format!(
                "Content-Type no permitido: {content_type}"
            )));
        }

        let bytes = to_bytes(req.into_body(), cfg.max_bytes)
            .await
            .map_err(|_| {
                ApiError::bad_request(format!(
                    "El archivo excede el tamaño máximo permitido ({} bytes)",
                    cfg.max_bytes
                ))
            })?;

        Ok(Self {
            content_type,
            bytes,
        })
    }
}

/// Parte individual extraída de un cuerpo `multipart/form-data`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MultipartPart {
    pub name: String,
    pub filename: Option<String>,
    pub content_type: Option<String>,
    pub data: Vec<u8>,
}

/// Parser ligero de `multipart/form-data; boundary=...` sin dependencias externas.
pub fn parse_multipart_parts(content_type: &str, body: &[u8]) -> Result<Vec<MultipartPart>, ApiError> {
    let boundary = content_type
        .split(';')
        .find_map(|seg| seg.trim().strip_prefix("boundary="))
        .map(|b| b.trim_matches('"'))
        .ok_or_else(|| ApiError::bad_request("Falta 'boundary=' en multipart/form-data"))?;

    let delimiter = format!("--{boundary}").into_bytes();
    let raw_str = String::from_utf8_lossy(body);
    let delim_str = String::from_utf8_lossy(&delimiter);

    let mut parts = Vec::new();
    for chunk in raw_str.split(delim_str.as_ref()).skip(1) {
        let trimmed = chunk.trim_start_matches("\r\n").trim_start_matches('\n');
        if trimmed.starts_with("--") || trimmed.is_empty() {
            continue;
        }
        let Some((headers_part, data_part)) = trimmed
            .split_once("\r\n\r\n")
            .or_else(|| trimmed.split_once("\n\n"))
        else {
            continue;
        };

        let mut name = String::new();
        let mut filename = None;
        let mut part_ct = None;

        for hline in headers_part.lines() {
            let lower = hline.to_ascii_lowercase();
            if lower.starts_with("content-disposition:") {
                for seg in hline.split(';') {
                    let s = seg.trim();
                    if let Some(v) = s.strip_prefix("name=") {
                        name = v.trim_matches('"').to_string();
                    } else if let Some(v) = s.strip_prefix("filename=") {
                        filename = Some(v.trim_matches('"').to_string());
                    }
                }
            } else if lower.starts_with("content-type:") {
                part_ct = hline.split_once(':').map(|(_, v)| v.trim().to_string());
            }
        }

        let clean_data = data_part
            .strip_suffix("\r\n")
            .or_else(|| data_part.strip_suffix('\n'))
            .unwrap_or(data_part);

        parts.push(MultipartPart {
            name,
            filename,
            content_type: part_ct,
            data: clean_data.as_bytes().to_vec(),
        });
    }

    Ok(parts)
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{Router, body::Body, http::{Request as HttpRequest, StatusCode}, routing::post};
    use tower::ServiceExt;

    #[derive(Clone)]
    struct UploadState {
        cfg: UploadConfig,
    }
    impl AsRef<UploadConfig> for UploadState {
        fn as_ref(&self) -> &UploadConfig {
            &self.cfg
        }
    }

    async fn upload_handler(payload: UploadedPayload) -> Result<String, ApiError> {
        let parts = payload.multipart_parts()?;
        Ok(parts
            .first()
            .and_then(|p| p.filename.clone())
            .unwrap_or_else(|| "none".to_string()))
    }

    #[tokio::test]
    async fn uploaded_payload_enforces_limit_and_parses_multipart() {
        let state = UploadState {
            cfg: UploadConfig {
                max_bytes: 1024,
                allowed_content_types: vec!["multipart/form-data".to_string()],
            },
        };
        let app = Router::new()
            .route("/upload", post(upload_handler))
            .with_state(state);

        let multipart_body = "--BOUNDARY\r\nContent-Disposition: form-data; name=\"file\"; filename=\"avatar.png\"\r\nContent-Type: image/png\r\n\r\nPNGDATA\r\n--BOUNDARY--\r\n";

        let req_ok = HttpRequest::builder()
            .method("POST")
            .uri("/upload")
            .header(CONTENT_TYPE, "multipart/form-data; boundary=BOUNDARY")
            .body(Body::from(multipart_body))
            .unwrap();
        let res_ok = app.clone().oneshot(req_ok).await.unwrap();
        assert_eq!(res_ok.status(), StatusCode::OK);

        // Excede max_bytes -> 400
        let big_body = "x".repeat(2048);
        let req_big = HttpRequest::builder()
            .method("POST")
            .uri("/upload")
            .header(CONTENT_TYPE, "multipart/form-data; boundary=BOUNDARY")
            .body(Body::from(big_body))
            .unwrap();
        let res_big = app.oneshot(req_big).await.unwrap();
        assert_eq!(res_big.status(), StatusCode::BAD_REQUEST);
    }
}
