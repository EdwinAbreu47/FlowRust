# 06 — OpenAPI 3.1 y Swagger / Scalar UI Automáticos

## Estado de Implementación
- [x] Especificación de generación OpenAPI 3.1 desde el AST.
- [x] Generador `openapi.rs` en `flowrust-compiler` (Fase 7).
- [x] Endpoints `/openapi.json` y `/docs` en `flowrust-runtime` (Fase 7).

---

## Resumen

FlowRust genera automáticamente una especificación **OpenAPI 3.1** (`GET /openapi.json`) y una interfaz interactiva (`GET /docs`) a partir de los contratos explícitos del archivo `.fr` (`@group`, `@get`, `@post`, `@patch`, `@delete`, `struct` DTOs, atributos `@min_len`/`@max_len`/`@email`/`@range` y seguridad `AuthUser` / `@require_role`), sin requerir anotaciones manuales ni macros proc-macro pesadas.

---

## Reglas Semánticas

1. **Rutas y operaciones:**
   - Cada módulo `@group("/api/v1/...")` y función `@get`, `@post`, `@patch`, `@delete` genera una entrada en `paths`.
   - Parámetros `{id}` en la ruta o `Path(id): Path[int]` se mapean automáticamente a `parameters` con `in: "path"`.
   - `ValidatedJson(dto): ValidatedJson[Dto]` o `Json(dto): Json[Dto]` se mapean a `requestBody` (`application/json`) referenciando `#/components/schemas/Dto`.
2. **Esquemas de DTOs y Validaciones:**
   - Todos los `struct` usados como entrada/salida se registran en `components.schemas` con sus tipos JSON (`int` → `integer`, `float` → `number`, `str` → `string`, `bool` → `boolean`, `list[T]` → `array`, `Option[T]` → opcional).
   - Atributos como `@min_len(n)`, `@max_len(n)`, `@email`, `@range(min, max)` se reflejan en `minLength`, `maxLength`, `format: "email"`, `minimum`, `maximum`.
3. **Seguridad Bearer JWT y `ApiError`:**
   - Si la ruta recibe `auth: AuthUser` o tiene `@require_role(...)`, se añade `security: [{ "bearerAuth": [] }]` y respuestas `401` / `403` referenciando `#/components/schemas/ApiError`.
   - Todas las rutas incluyen `422` (si usan `ValidatedJson`) y `500` con el esquema unificado `ApiError`.

---

## Mapeo a Rust

```rust
let app = Router::new()
    .nest("/api/v1/tasks", tasks_routes::router())
    .merge(openapi_router(OPENAPI_SPEC_JSON))
    .with_state(state);
```
