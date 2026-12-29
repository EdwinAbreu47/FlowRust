pub mod config;
pub mod cron;
pub mod db;
pub mod error;
pub mod fluent_validation;
pub mod helpers;
pub mod jobs;
pub mod mediator;
pub mod middleware;
pub mod observability;
pub mod openapi;
pub mod pagination;
pub mod realtime;
pub mod security;
pub mod uploads;
pub mod validation;
pub mod ws;

pub mod prelude {
    pub use crate::config::AppConfig;
    pub use crate::cron::spawn_cron_task;
    pub use crate::db::{MigrationStep, Migrator, run_in_tx};
    pub use crate::error::{
        ApiCreated, ApiError, ApiResponse, ApiResult, RawApiCreated, RawApiResult,
        ValidationFailure, created, created_msg, no_content, ok, ok_msg, raw_created, raw_ok,
    };
    pub use crate::fluent_validation::{FluentField, FluentValidator, RuleBuilder, ValidationResult};
    pub use crate::helpers::{OptionExt, VecExt};
    pub use crate::jobs::{BackgroundJob, JobQueue};
    pub use crate::mediator::{Command, CommandHandler, Mediator, Query, QueryHandler};
    pub use crate::middleware::{RateLimiter, build_cors_layer, rate_limit_middleware};
    pub use crate::observability::{health_router, request_logging_middleware};
    pub use crate::openapi::openapi_router;
    pub use crate::pagination::{Page, PageQuery, paginate_select};
    pub use crate::realtime::{SseChannel, SseSender};
    pub use crate::security::{
        AuthUser, Claims, JwtConfig, hash_password, issue_token, require_any_role, require_role,
        verify_password, verify_token,
    };
    pub use crate::uploads::{MultipartPart, UploadConfig, UploadedPayload, parse_multipart_parts};
    pub use crate::validation::{Validatable, ValidatedJson};
    pub use crate::ws::{RealtimeHub, RealtimeMessage};
    pub use async_trait::async_trait;
    pub use chrono::{DateTime, Utc};
    pub use tower_http::request_id::{MakeRequestUuid, PropagateRequestIdLayer, SetRequestIdLayer};
    pub use uuid::Uuid;
}
