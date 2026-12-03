# 02 — Capa ORM estilo SeaORM

## Estado de Implementación
- [x] Especificación de `entity`, atributos, relaciones y consultas.
- [x] Parser de `entity` y atributos `@table`, `@primary_key`, `@has_many`, `@belongs_to` (Fase 1 / Fase 3).
- [x] Codegen a `sea_orm::entity::prelude::*` (Fase 3).
- [x] Soporte de migraciones integradas en `flowrust-cli` (Fase 3).

---

## Resumen

FlowRust integra **SeaORM** como capa de persistencia asíncrona. En lugar de escribir manualmente múltiples módulos (`Model`, `Column`, `Relation`, `ActiveModel`), el desarrollador declara una `entity` limpia con atributos declarativos (`@table`, `@primary_key`, `@unique`, `@has_many`, `@belongs_to`), y el compilador genera el código idiomatico de SeaORM.

---

## Sintaxis y Ejemplo (`.fr`)

```flowrust
@table("tasks")
entity Task {
    @primary_key
    id: int

    @unique
    slug: str

    title: str
    completed: bool
    owner_id: int

    @belongs_to(entity = "User", from = "owner_id", to = "id")
    owner: Option[User]
}

async fn create_task(ref db: DatabaseConnection, title: str, owner_id: int) -> Result[Task, ApiError] {
    let model = TaskActiveModel {
        title: Set(title),
        completed: Set(false),
        owner_id: Set(owner_id),
        ..Default.default()
    }
    let saved = model.insert(db).await?
    return Ok(saved)
}

async fn list_pending_tasks(ref db: DatabaseConnection, owner_id: int) -> Result[list[Task], ApiError] {
    let tasks = Task.find()
        .filter(TaskColumn.OwnerId.eq(owner_id))
        .filter(TaskColumn.Completed.eq(false))
        .order_by_asc(TaskColumn.Id)
        .all(db)
        .await?
    return Ok(tasks)
}
```

---

## Reglas Semánticas

1. **Entidades separadas de DTOs:** Una `entity` representa una tabla de base de datos y nunca debe exponerse directamente como entrada HTTP; se transforma hacia/desde DTOs explícitos.
2. **Atributos soportados en campos:**
   - `@primary_key` (por defecto `auto_increment = true`; puede configurarse `@primary_key(auto_increment = false)`).
   - `@unique`
   - `@nullable` (o tipo `Option[T]`)
   - `@default(...)`
   - `@has_many(entity = "...")` y `@belongs_to(entity = "...", from = "...", to = "...")`.
3. **Mutaciones explícitas con `ActiveModel` y `Set(...)`:** Las inserciones y actualizaciones utilizan `Set(valor)` para distinguir campos modificados de campos no tocados (`NotSet`).
4. **Propagación de errores con `?`:** Los errores de `sea_orm::DbErr` se convierten automáticamente en `ApiError::Internal` (o `ApiError::Conflict` / `ApiError::NotFound` según corresponda) mediante `From<DbErr> for ApiError`.

---

## Mapeo a Rust

```rust
pub mod task {
    use sea_orm::entity::prelude::*;
    use serde::{Deserialize, Serialize};

    #[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel, Serialize, Deserialize)]
    #[sea_orm(table_name = "tasks")]
    pub struct Model {
        #[sea_orm(primary_key)]
        pub id: i64,
        #[sea_orm(unique)]
        pub slug: String,
        pub title: String,
        pub completed: bool,
        pub owner_id: i64,
    }
    // Relation + ActiveModelBehavior generados automáticamente
}
```

---

## Casos de Uso y Decisiones

- **¿Por qué SeaORM?** Es 100% asíncrono sobre `tokio`/`sqlx`, soporta PostgreSQL, MySQL y SQLite, y ofrece tipado fuerte en tiempo de compilación sin macros mágicas ocultas en tiempo de ejecución.
- **Migraciones:** En la Fase 3 se generarán estructuras `sea_orm_migration::MigrationTrait` desde comandos `flowrust migrate`.
