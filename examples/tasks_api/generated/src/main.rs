use std::sync::Arc;

use axum::{
    Json, Router,
    extract::State,
    http::StatusCode,
    routing::get,
};
use flowrust_runtime::prelude::*;
use sea_orm::{ActiveModelTrait, ColumnTrait, Database, DatabaseConnection, EntityTrait, QueryFilter, Set};
use serde::{Deserialize, Serialize};
use tower_http::{
    cors::CorsLayer,
    request_id::{MakeRequestUuid, PropagateRequestIdLayer, SetRequestIdLayer},
};

// --- Entidad generada estilo SeaORM ---
pub mod task {
    use sea_orm::entity::prelude::*;
    use serde::{Deserialize, Serialize};

    #[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel, Serialize, Deserialize)]
    #[sea_orm(table_name = "tasks")]
    pub struct Model {
        #[sea_orm(primary_key)]
        pub id: i64,
        pub title: String,
        pub completed: bool,
        pub owner_id: i64,
    }

    #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
    pub enum Relation {}

    impl ActiveModelBehavior for ActiveModel {}
}

// --- DTOs y Validación ---
#[derive(Debug, Deserialize)]
pub struct CreateTaskDto {
    pub title: String,
}

impl Validatable for CreateTaskDto {
    fn validate(&self) -> Result<(), ApiError> {
        if self.title.trim().len() < 3 {
            return Err(ApiError::validation(
                "title",
                "Title must be at least 3 characters",
            ));
        }
        Ok(())
    }
}

#[derive(Debug, Serialize)]
pub struct TaskResponseDto {
    pub id: i64,
    pub title: String,
    pub completed: bool,
    pub owner_id: i64,
}

// --- Mediator: Command + Handler ---
pub struct CreateTaskCmd {
    pub title: String,
    pub owner_id: i64,
}

impl Command for CreateTaskCmd {
    type Response = TaskResponseDto;
}

pub struct CreateTaskHandler {
    pub db: Arc<DatabaseConnection>,
}

#[async_trait]
impl CommandHandler<CreateTaskCmd> for CreateTaskHandler {
    async fn handle(&self, cmd: CreateTaskCmd) -> Result<TaskResponseDto, ApiError> {
        let active = task::ActiveModel {
            title: Set(cmd.title),
            completed: Set(false),
            owner_id: Set(cmd.owner_id),
            ..Default::default()
        };
        let saved = active.insert(self.db.as_ref()).await?;
        Ok(TaskResponseDto {
            id: saved.id,
            title: saved.title,
            completed: saved.completed,
            owner_id: saved.owner_id,
        })
    }
}

// --- Estado compartido (DI explícita con Arc) ---
#[derive(Clone)]
pub struct AppState {
    pub db: Arc<DatabaseConnection>,
    pub mediator: Arc<Mediator>,
    pub jwt: JwtConfig,
}

impl AsRef<JwtConfig> for AppState {
    fn as_ref(&self) -> &JwtConfig {
        &self.jwt
    }
}

// --- Rutas HTTP ---
async fn list_my_tasks(
    auth: AuthUser,
    State(state): State<AppState>,
) -> Result<Json<Vec<TaskResponseDto>>, ApiError> {
    require_role(&auth, "member")?;
    let user_id = auth.user_id()?;

    let rows = task::Entity::find()
        .filter(task::Column::OwnerId.eq(user_id))
        .all(state.db.as_ref())
        .await?;

    let items = rows
        .into_iter()
        .map(|t| TaskResponseDto {
            id: t.id,
            title: t.title,
            completed: t.completed,
            owner_id: t.owner_id,
        })
        .collect();

    Ok(Json(items))
}

async fn create_task(
    auth: AuthUser,
    State(state): State<AppState>,
    ValidatedJson(dto): ValidatedJson<CreateTaskDto>,
) -> Result<(StatusCode, Json<TaskResponseDto>), ApiError> {
    require_role(&auth, "member")?;
    let cmd = CreateTaskCmd {
        title: dto.title,
        owner_id: auth.user_id()?,
    };
    let created = state.mediator.send(cmd).await?;
    Ok((StatusCode::CREATED, Json(created)))
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let db = Arc::new(Database::connect("sqlite::memory:").await?);

    let mut mediator = Mediator::new();
    mediator.register_command(CreateTaskHandler { db: Arc::clone(&db) });

    let jwt_secret = std::env::var("JWT_SECRET")
        .unwrap_or_else(|_| "dev-only-secret-change-in-prod".to_string());

    let state = AppState {
        db,
        mediator: Arc::new(mediator),
        jwt: JwtConfig::new(jwt_secret, 3600),
    };

    let tasks_router = Router::new().route("/", get(list_my_tasks).post(create_task));

    let app = Router::new()
        .nest("/api/v1/tasks", tasks_router)
        .layer(CorsLayer::permissive())
        .layer(PropagateRequestIdLayer::x_request_id())
        .layer(SetRequestIdLayer::x_request_id(MakeRequestUuid))
        .with_state(state);

    let listener = tokio::net::TcpListener::bind("127.0.0.1:3000").await?;
    println!("FlowRust tasks_api escuchando en http://127.0.0.1:3000");
    axum::serve(listener, app).await?;
    Ok(())
}
