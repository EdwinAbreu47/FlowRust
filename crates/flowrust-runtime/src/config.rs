use std::collections::HashMap;

use crate::error::ApiError;

/// Configuración tipada de aplicación cargada desde variables de entorno y archivo `.env`.
#[derive(Debug, Clone)]
pub struct AppConfig {
    pub database_url: String,
    pub jwt_secret: String,
    pub jwt_ttl_seconds: i64,
    pub cors_origins: Vec<String>,
    pub rate_limit_max: u32,
    pub rate_limit_window_secs: u64,
    pub server_addr: String,
    pub redis_url: Option<String>,
    pub realtime_channel: String,
}

impl AppConfig {
    /// Carga configuración estricta desde entorno / `.env` (falla rápido si falta `JWT_SECRET` o `DATABASE_URL`).
    pub fn from_env() -> Result<Self, ApiError> {
        let dotenv = load_dotenv_file(".env");
        let database_url = read_var("DATABASE_URL", &dotenv)
            .ok_or_else(|| ApiError::internal("Missing DATABASE_URL environment variable"))?;
        let jwt_secret = read_var("JWT_SECRET", &dotenv)
            .ok_or_else(|| ApiError::internal("Missing JWT_SECRET environment variable"))?;

        Ok(Self {
            database_url,
            jwt_secret,
            jwt_ttl_seconds: parse_var("JWT_TTL_SECONDS", &dotenv, 3600),
            cors_origins: parse_origins(read_var("CORS_ORIGINS", &dotenv)),
            rate_limit_max: parse_var("RATE_LIMIT_MAX", &dotenv, 100),
            rate_limit_window_secs: parse_var("RATE_LIMIT_WINDOW_SECS", &dotenv, 60),
            server_addr: read_var("SERVER_ADDR", &dotenv)
                .unwrap_or_else(|| "127.0.0.1:3000".to_string()),
            redis_url: read_var("REDIS_URL", &dotenv).filter(|s| !s.trim().is_empty()),
            realtime_channel: read_var("REALTIME_CHANNEL", &dotenv)
                .unwrap_or_else(|| "flowrust:realtime".to_string()),
        })
    }

    /// Carga configuración desde entorno / `.env` con valores seguros por defecto para desarrollo local.
    pub fn from_env_or_dev() -> Self {
        let dotenv = load_dotenv_file(".env");
        Self {
            database_url: read_var("DATABASE_URL", &dotenv)
                .unwrap_or_else(|| "sqlite::memory:".to_string()),
            jwt_secret: read_var("JWT_SECRET", &dotenv)
                .unwrap_or_else(|| "dev-only-secret-change-in-prod".to_string()),
            jwt_ttl_seconds: parse_var("JWT_TTL_SECONDS", &dotenv, 3600),
            cors_origins: parse_origins(read_var("CORS_ORIGINS", &dotenv)),
            rate_limit_max: parse_var("RATE_LIMIT_MAX", &dotenv, 100),
            rate_limit_window_secs: parse_var("RATE_LIMIT_WINDOW_SECS", &dotenv, 60),
            server_addr: read_var("SERVER_ADDR", &dotenv)
                .unwrap_or_else(|| "127.0.0.1:3000".to_string()),
            redis_url: read_var("REDIS_URL", &dotenv).filter(|s| !s.trim().is_empty()),
            realtime_channel: read_var("REALTIME_CHANNEL", &dotenv)
                .unwrap_or_else(|| "flowrust:realtime".to_string()),
        }
    }
}

pub fn parse_dotenv_str(content: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for raw_line in content.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some((k, v)) = line.split_once('=') {
            let key = k.trim().to_string();
            let val = v.trim().trim_matches('"').trim_matches('\'').to_string();
            if !key.is_empty() {
                map.insert(key, val);
            }
        }
    }
    map
}

fn load_dotenv_file(path: &str) -> HashMap<String, String> {
    let candidates = if path == ".env" {
        vec![".env", "../.env", "../../.env"]
    } else {
        vec![path]
    };
    for candidate in candidates {
        if let Ok(content) = std::fs::read_to_string(candidate) {
            return parse_dotenv_str(&content);
        }
    }
    HashMap::new()
}

fn read_var(key: &str, dotenv: &HashMap<String, String>) -> Option<String> {
    std::env::var(key)
        .ok()
        .filter(|v| !v.is_empty())
        .or_else(|| dotenv.get(key).cloned())
}

fn parse_var<T: std::str::FromStr>(key: &str, dotenv: &HashMap<String, String>, default: T) -> T {
    read_var(key, dotenv)
        .and_then(|v| v.parse::<T>().ok())
        .unwrap_or(default)
}

fn parse_origins(raw: Option<String>) -> Vec<String> {
    match raw {
        Some(val) if !val.trim().is_empty() => val
            .split(',')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect(),
        _ => vec!["http://localhost:3000".to_string()],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_dotenv_entries_cleanly() {
        let env_txt = "# Comentario\nDATABASE_URL=\"sqlite://notes.db?mode=rwc\"\nJWT_SECRET=super_secret_123\nRATE_LIMIT_MAX=250\n";
        let map = parse_dotenv_str(env_txt);
        assert_eq!(map.get("DATABASE_URL").unwrap(), "sqlite://notes.db?mode=rwc");
        assert_eq!(map.get("JWT_SECRET").unwrap(), "super_secret_123");
        assert_eq!(map.get("RATE_LIMIT_MAX").unwrap(), "250");
    }
}
