# 04 — Interfaces, Inyección de Dependencias y Mediator

## Estado de Implementación
- [x] Especificación de `interface`, estado compartido `Arc` y patrón `Mediator`.
- [x] Implementación de `Mediator`, `Command`, `Query`, `CommandHandler`, `QueryHandler` en `flowrust-runtime` (Fase 0).
- [x] Codegen de `interface` → `trait` y registro automático de `CommandHandler` / `QueryHandler` (Fase 2 / Fase 4).

---

## Resumen

FlowRust separa los contratos de negocio de su implementación mediante `interface` (compilado a `trait` en Rust) e inyección de dependencias explícita basada en `Arc[T]`. De forma **opcional y modular**, incluye un patrón **Mediator** (`Command` / `Query` + `Handler` + `Mediator.send` / `Mediator.query`) para desacoplar controladores HTTP de la lógica de negocio compleja sin obligarlo en CRUDs simples.

---

## Sintaxis y Ejemplo (`.fr`)

```flowrust
interface TaskRepository {
    async fn find_by_id(ref self, id: long): Result[Option[TaskModel], ApiError]
}

struct CreateTaskCmd {
    title: string
    owner_id: long
}

impl Command for CreateTaskCmd {
    type Response = TaskResponseDto
}

struct CreateTaskHandler {
    db: Arc[DatabaseConnection]
}

impl CommandHandler[CreateTaskCmd] for CreateTaskHandler {
    async fn handle(ref self, cmd: CreateTaskCmd): Result[TaskResponseDto, ApiError] {
        // Lógica de negocio desacoplada de HTTP
    }
}

// En el endpoint HTTP:
let res = state.mediator.send(CreateTaskCmd { title: dto.title, owner_id: user.id }).await?
```

---

## Reglas Semánticas

1. **No obligatorio:** Un endpoint puede llamar directamente a SeaORM en casos simples, o delegar en `state.mediator.send(...)` / `state.mediator.query(...)` cuando haya reglas de negocio, eventos o múltiples repositorios.
2. **Contratos `interface`:** Se traducen a `#[async_trait] pub trait Nombre: Send + Sync` para ser seguros en entornos multihilo de `tokio`.
3. **Inyección de Dependencias explícita:**
   - Dependencias singleton (pool DB, configuración JWT, Mediator, repositorios) viven en `AppState` envueltas en `Arc<T>`.
   - Dependencias *scoped* por petición (como `AuthUser` o `RequestId`) se extraen directamente en la firma del handler HTTP de `axum`.
4. **Mediator tipado:**
   - `Command` representa una operación que muta estado.
   - `Query` representa una operación de solo lectura.
   - Cada `Command` o `Query` tiene un único `Handler` registrado en `Mediator`.

---

## Mapeo a Rust

```rust
#[async_trait]
pub trait CommandHandler<C: Command>: Send + Sync {
    async fn handle(&self, cmd: C) -> Result<C::Response, ApiError>;
}

// Registro al iniciar la app:
let mut mediator = Mediator::new();
mediator.register_command(CreateTaskHandler { db: db.clone() });
let mediator = Arc::new(mediator);
```

---

## Casos de Uso y Decisiones

- **¿Por qué `TypeId` + `Arc<dyn Any + Send + Sync>` en `Mediator`?** Permite registrar cualquier número de `CommandHandler` y `QueryHandler` de forma modular sin requerir un enum gigante ni macros proc-macro complejas en la Fase 0, manteniendo una API 100% tipada en `send::<C>(cmd)` y `query::<Q>(q)`.
