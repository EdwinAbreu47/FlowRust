# 03 — Routing HTTP, DTOs, Validación y `ApiError`

## Estado de Implementación
- [x] Especificación de rutas, DTOs, `ValidatedJson` y `ApiError`.
- [x] Implementación de `ApiError` y `ValidatedJson<T>` en `flowrust-runtime` (Fase 0 / Fase 4 con `validate()`).
- [x] Parser y codegen de `@group`, `@get`, `@post`, `@patch`, `@delete` hacia `axum::Router` y validación declarativa (`@min_len`, `@max_len`, `@not_empty`, `@email`, `@range`) (Fase 4).

---

## Resumen

FlowRust construye endpoints HTTP sobre **Axum** utilizando atributos declarativos (`@group`, `@get`, `@post`, `@patch`, `@delete`), DTOs explícitos separados de las entidades de base de datos, validación automática (`ValidatedJson[T]` + `validar()`), y un tipo de error unificado **`ApiError`** que garantiza respuestas JSON consistentes en toda la API.

---

## Sintaxis y Ejemplo (`.fr`)

```flowrust
struct CreateTaskDto {
    @min_len(3)
    @max_len(120)
    title: str
    description: Option[str]
}

impl CreateTaskDto {
    fn validate(ref self) -> Result[(), ApiError] {
        if self.title.trim() == "reserved" {
            return Err(ApiError.validation("title", "Title cannot be 'reserved'"))
        }
        return Ok(())
    }
}

struct TaskResponseDto {
    id: int
    title: str
    completed: bool
}

@group("/api/v1/tasks")
mod tasks_routes {
    @get("/")
    async fn list_tasks(
        State(ref state): State[AppState]
    ) -> Result[Json[list[TaskResponseDto]], ApiError] {
        // ...
    }

    @post("/")
    async fn create_task(
        State(ref state): State[AppState],
        ValidatedJson(dto): ValidatedJson[CreateTaskDto]
    ) -> Result[(StatusCode, Json[TaskResponseDto]), ApiError] {
        // ...
    }
}
```

---

## Reglas Semánticas

1. **DTOs dedicados:** Ningún endpoint recibe o retorna una `entity` directamente sin mapearla a un `struct` DTO de entrada/salida.
2. **Validación automática (`ValidatedJson[T]`):**
   - Todo DTO de entrada implementa el trait `Validatable`.
   - El extractor `ValidatedJson<T>` deserializa el cuerpo JSON (devolviendo `400 Bad Request` si el JSON es inválido) y ejecuta `dto.validar()`. Si falla, retorna `422 Unprocessable Entity` con `ApiError`.
3. **Formato unificado de `ApiError`:**
   Toda respuesta de error HTTP devuelve JSON con la forma:
   ```json
   {
     "codigo": "VALIDATION_ERROR",
     "mensaje": "Error de validación en los datos enviados",
     "detalles": {
       "campo": "title",
       "motivo": "El título debe tener al menos 3 caracteres"
     }
   }
   ```
   Variantes principales:
   - `ApiError::BadRequest` → `400`
   - `ApiError::Unauthorized` → `401`
   - `ApiError::Forbidden` → `403`
   - `ApiError::NotFound` → `404`
   - `ApiError::Conflict` → `409`
   - `ApiError::Validation` → `422`
   - `ApiError::Internal` → `500` (oculta detalles sensibles internos en producción)

---

## Mapeo a Rust

```rust
let tasks_router = Router::new()
    .route("/", get(list_tasks).post(create_task));

let app = Router::new()
    .nest("/api/v1/tasks", tasks_router)
    .with_state(state);
```

---

## Casos de Uso y Decisiones

- **¿Por qué un `ApiError` único?** Evita que cada controlador invente formatos de error distintos y permite que `jsonwebtoken`, `sea_orm`, `serde_json` y `Validatable` conviertan sus errores mediante `?` directamente en respuestas HTTP limpias.
