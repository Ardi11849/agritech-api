use sqlx::postgres::{PgConnectOptions, PgSslMode};
use std::env;

use crate::common::error::AppError;

#[derive(Debug, Clone)]
pub struct AppConfig {
    pub port: u16,
    pub host: String,
    pub db_port: u16,
    pub db_user: String,
    pub db_pass: String,
    pub db_name: String,
    pub database_url: String,
    pub db_max_connections: u32,
    pub db_min_connections: u32,
    pub db_idle_timeout_secs: u64,
    pub db_max_lifetime_secs: u64,
    pub db_acquire_timeout_secs: u64,
    pub jwt_secret: String,
    pub jwt_expiration_hours: i64,
    pub env: String,
    pub enable_swagger: bool,
}

impl AppConfig {
    pub fn from_env() -> Self {
        dotenvy::dotenv().ok();

        let port = env::var("PORT")
            .ok()
            .and_then(|p| p.parse::<u16>().ok())
            .unwrap_or(8080);

        let host = env::var("DB_HOST").unwrap_or_else(|_| "localhost".to_string());
        let db_port = env::var("DB_PORT")
            .ok()
            .and_then(|p| p.parse::<u16>().ok())
            .unwrap_or(5432);
        let db_user = env::var("DB_USER").unwrap_or_else(|_| "postgres".to_string());
        let db_pass = env::var("DB_PASSWORD")
            .map(|p| p.trim_matches('\'').trim_matches('"').to_string())
            .unwrap_or_else(|_| "postgres".to_string());
        let db_name = env::var("DB_NAME").unwrap_or_else(|_| "postgres".to_string());

        let database_url = env::var("DATABASE_URL").unwrap_or_else(|_| {
            let encoded_user = db_user.replace('@', "%40").replace(':', "%3A");
            let encoded_pass = db_pass
                .replace('%', "%25")
                .replace('#', "%23")
                .replace('@', "%40")
                .replace(':', "%3A")
                .replace('/', "%2F");
            format!("postgres://{encoded_user}:{encoded_pass}@{host}:{db_port}/{db_name}")
        });

        let db_max_connections = env::var("DB_MAX_CONNECTIONS")
            .ok()
            .and_then(|v| v.parse::<u32>().ok())
            .map(|v| v.max(1))
            .unwrap_or(5);

        let db_min_connections = env::var("DB_MIN_CONNECTIONS")
            .ok()
            .and_then(|v| v.parse::<u32>().ok())
            .unwrap_or(0)
            .min(db_max_connections);

        let db_idle_timeout_secs = env::var("DB_IDLE_TIMEOUT_SECS")
            .ok()
            .and_then(|v| v.parse::<u64>().ok())
            .unwrap_or(60);

        let db_max_lifetime_secs = env::var("DB_MAX_LIFETIME_SECS")
            .ok()
            .and_then(|v| v.parse::<u64>().ok())
            .unwrap_or(1800);

        let db_acquire_timeout_secs = env::var("DB_ACQUIRE_TIMEOUT_SECS")
            .ok()
            .and_then(|v| v.parse::<u64>().ok())
            .unwrap_or(15);

        let jwt_secret = env::var("JWT_SECRET")
            .unwrap_or_else(|_| "default_secret_key_change_in_production".to_string());

        let jwt_expiration_hours = env::var("JWT_EXPIRATION_HOURS")
            .ok()
            .and_then(|h| h.parse::<i64>().ok())
            .unwrap_or(24);

        let env = env::var("ENV").unwrap_or_else(|_| "development".to_string());

        let enable_swagger = env::var("ENABLE_SWAGGER")
            .map(|v| v.to_lowercase() == "true" || v == "1")
            .unwrap_or(true);

        Self {
            port,
            host,
            db_port,
            db_user,
            db_pass,
            db_name,
            database_url,
            db_max_connections,
            db_min_connections,
            db_idle_timeout_secs,
            db_max_lifetime_secs,
            db_acquire_timeout_secs,
            jwt_secret,
            jwt_expiration_hours,
            env,
            enable_swagger,
        }
    }

    pub fn pg_connect_options(&self) -> Result<PgConnectOptions, AppError> {
        let mut options = if let Ok(raw_url) = env::var("DATABASE_URL") {
            raw_url
                .parse::<PgConnectOptions>()
                .map_err(|e| AppError::Database(format!("Invalid DATABASE_URL: {e}")))?
        } else {
            PgConnectOptions::new()
                .host(&self.host)
                .port(self.db_port)
                .username(&self.db_user)
                .password(&self.db_pass)
                .database(&self.db_name)
                .ssl_mode(PgSslMode::Prefer)
        };

        let disable_stmt_cache = env::var("DB_DISABLE_STATEMENT_CACHE")
            .map(|v| v.eq_ignore_ascii_case("true") || v == "1")
            .unwrap_or(false);
        if disable_stmt_cache || options.get_port() == 6543 {
            options = options.statement_cache_capacity(0);
        }

        Ok(options)
    }
}
