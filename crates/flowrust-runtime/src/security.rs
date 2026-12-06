use argon2::{
    Argon2,
    password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString},
};
use rand_core::OsRng;
use axum::{
    extract::FromRequestParts,
    http::{header::AUTHORIZATION, request::Parts},
};
use chrono::Utc;
use jsonwebtoken::{DecodingKey, EncodingKey, Header, Validation, decode, encode};
use serde::{Deserialize, Serialize};

use crate::error::ApiError;

/// Claims tipados estándar para tokens JWT en FlowRust.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Claims {
    pub sub: String,
    pub roles: Vec<String>,
    pub iat: i64,
    pub exp: i64,
}

/// Configuración de firma y validación JWT.
#[derive(Clone)]
pub struct JwtConfig {
    secret: String,
    ttl_seconds: i64,
}

impl JwtConfig {
    pub fn new(secret: impl Into<String>, ttl_seconds: i64) -> Self {
        Self {
            secret: secret.into(),
            ttl_seconds,
        }
    }

    /// Carga `JWT_SECRET` desde el entorno; falla rápido si no está definido.
    pub fn from_env() -> Result<Self, ApiError> {
        let secret = std::env::var("JWT_SECRET")
            .map_err(|_| ApiError::internal("Variable de entorno JWT_SECRET no definida"))?;
        let ttl_seconds = std::env::var("JWT_TTL_SECONDS")
            .ok()
            .and_then(|v| v.parse::<i64>().ok())
            .unwrap_or(3600);
        Ok(Self::new(secret, ttl_seconds))
    }
}

/// Emite un token JWT firmado con HS256.
pub fn issue_token(
    config: &JwtConfig,
    subject: impl Into<String>,
    roles: impl IntoIterator<Item = impl Into<String>>,
) -> Result<String, ApiError> {
    let now = Utc::now().timestamp();
    let claims = Claims {
        sub: subject.into(),
        roles: roles.into_iter().map(Into::into).collect(),
        iat: now,
        exp: now + config.ttl_seconds,
    };

    encode(
        &Header::default(),
        &claims,
        &EncodingKey::from_secret(config.secret.as_bytes()),
    )
    .map_err(|err| ApiError::internal(format!("Error firmando JWT: {err}")))
}

/// Valida un token JWT y devuelve sus `Claims` tipados.
pub fn verify_token(config: &JwtConfig, token: &str) -> Result<Claims, ApiError> {
    let data = decode::<Claims>(
        token,
        &DecodingKey::from_secret(config.secret.as_bytes()),
        &Validation::default(),
    )
    .map_err(|_| ApiError::unauthorized("Token inválido o expirado"))?;

    Ok(data.claims)
}

/// Usuario autenticado extraído automáticamente de `Authorization: Bearer <token>`.
#[derive(Debug, Clone)]
pub struct AuthUser {
    pub claims: Claims,
}

impl AuthUser {
    pub fn subject(&self) -> &str {
        &self.claims.sub
    }

    pub fn user_id(&self) -> Result<i64, ApiError> {
        self.claims
            .sub
            .parse::<i64>()
            .map_err(|_| ApiError::unauthorized("El identificador de usuario en el token no es numérico"))
    }

    pub fn has_role(&self, role: &str) -> bool {
        self.claims.roles.iter().any(|r| r == role)
    }
}

/// Verifica que el usuario autenticado posea el rol requerido; de lo contrario retorna `403 Forbidden`.
pub fn require_role(user: &AuthUser, role: &str) -> Result<(), ApiError> {
    if user.has_role(role) {
        Ok(())
    } else {
        Err(ApiError::forbidden(format!(
            "Se requiere el rol '{role}' para acceder a este recurso"
        )))
    }
}

/// Verifica que el usuario autenticado posea al menos uno de los roles permitidos (`403 Forbidden`).
pub fn require_any_role(user: &AuthUser, roles: &[&str]) -> Result<(), ApiError> {
    if roles.iter().any(|r| user.has_role(r)) {
        Ok(())
    } else {
        Err(ApiError::forbidden(format!(
            "Se requiere alguno de los roles [{}] para acceder a este recurso",
            roles.join(", ")
        )))
    }
}

impl<S> FromRequestParts<S> for AuthUser
where
    S: Send + Sync + AsRef<JwtConfig>,
{
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        let auth_header = parts
            .headers
            .get(AUTHORIZATION)
            .and_then(|value| value.to_str().ok())
            .ok_or_else(|| ApiError::unauthorized("Falta encabezado Authorization"))?;

        let token = auth_header
            .strip_prefix("Bearer ")
            .ok_or_else(|| ApiError::unauthorized("Formato esperado: Bearer <token>"))?;

        let claims = verify_token(state.as_ref(), token)?;
        Ok(Self { claims })
    }
}

/// Genera un hash Argon2id seguro con salt aleatorio.
pub fn hash_password(password: &str) -> Result<String, ApiError> {
    let salt = SaltString::generate(&mut OsRng);
    let argon2 = Argon2::default();
    argon2
        .hash_password(password.as_bytes(), &salt)
        .map(|hash| hash.to_string())
        .map_err(|err| ApiError::internal(format!("Error al cifrar contraseña: {err}")))
}

/// Verifica una contraseña en texto plano contra un hash Argon2id almacenado.
pub fn verify_password(password: &str, password_hash: &str) -> Result<bool, ApiError> {
    let parsed_hash = PasswordHash::new(password_hash)
        .map_err(|_| ApiError::internal("Hash de contraseña almacenado inválido"))?;

    Ok(Argon2::default()
        .verify_password(password.as_bytes(), &parsed_hash)
        .is_ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jwt_roundtrip_and_role_guard() {
        let cfg = JwtConfig::new("super-secret-test-key-123456", 3600);
        let token = issue_token(&cfg, "42", vec!["member".to_string()]).unwrap();
        let claims = verify_token(&cfg, &token).unwrap();

        assert_eq!(claims.sub, "42");
        assert_eq!(claims.roles, vec!["member"]);

        let user = AuthUser { claims };
        assert_eq!(user.user_id().unwrap(), 42);
        assert!(require_role(&user, "member").is_ok());
        assert!(require_role(&user, "admin").is_err());
    }

    #[test]
    fn argon2_hash_and_verify() {
        let hash = hash_password("MiClaveSegura123!").unwrap();
        assert!(verify_password("MiClaveSegura123!", &hash).unwrap());
        assert!(!verify_password("ClaveIncorrecta", &hash).unwrap());
    }

    #[tokio::test]
    async fn auth_user_extractor_enforces_401_and_403_over_http() {
        use axum::{Router, body::Body, http::{Request, StatusCode}, routing::get};
        use tower::ServiceExt;

        #[derive(Clone)]
        struct TestState {
            jwt: JwtConfig,
        }
        impl AsRef<JwtConfig> for TestState {
            fn as_ref(&self) -> &JwtConfig {
                &self.jwt
            }
        }

        async fn admin_only(auth: AuthUser) -> Result<&'static str, ApiError> {
            require_any_role(&auth, &["admin", "superadmin"])?;
            Ok("secret-ok")
        }

        let cfg = JwtConfig::new("test-secret-key-for-http-check", 3600);
        let app = Router::new()
            .route("/admin", get(admin_only))
            .with_state(TestState { jwt: cfg.clone() });

        // 1. Sin token -> 401
        let res_no_token = app
            .clone()
            .oneshot(Request::builder().uri("/admin").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(res_no_token.status(), StatusCode::UNAUTHORIZED);

        // 2. Token válido con rol "member" (no admin) -> 403
        let member_token = issue_token(&cfg, "10", vec!["member".to_string()]).unwrap();
        let res_forbidden = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/admin")
                    .header(AUTHORIZATION, format!("Bearer {member_token}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res_forbidden.status(), StatusCode::FORBIDDEN);

        // 3. Token válido con rol "admin" -> 200
        let admin_token = issue_token(&cfg, "1", vec!["admin".to_string()]).unwrap();
        let res_ok = app
            .oneshot(
                Request::builder()
                    .uri("/admin")
                    .header(AUTHORIZATION, format!("Bearer {admin_token}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res_ok.status(), StatusCode::OK);
    }
}
