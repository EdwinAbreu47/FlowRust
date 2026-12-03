# FlowRust — Roadmap de Implementación por Fases

Este documento centraliza el progreso técnico de **FlowRust**. Cada fase se marca con `[x]` conforme se implementa y verifica con pruebas automatizadas.

---

## Fase 0 — Fundamentos, Especificaciones y Base Verificable
- [x] Estructura del workspace Cargo (`flowrust-runtime`, `flowrust-compiler`, `flowrust-cli`, `examples/tasks_api/generated`).
- [x] Especificaciones fundacionales en `specs/` (`01` a `05`).
- [x] Implementación núcleo de `flowrust-runtime`:
  - [x] `ApiError` unificado + `IntoResponse` (`codigo`, `mensaje`, `detalles`).
  - [x] `Validatable` + extractor `ValidatedJson<T>`.
  - [x] `Mediator` (`Command`, `Query`, `CommandHandler`, `QueryHandler`).
  - [x] Seguridad (`JwtConfig`, `Claims`, `AuthUser`, `require_role`, `argon2`).
- [x] Ejemplo completo `tasks_api` en `.fr` y su equivalente Rust compilable.
- [x] Verificación inicial con `cargo check --workspace` y `cargo test --workspace` (0 advertencias, 5/5 pruebas unitarias en `flowrust-runtime` aprobadas).

## Fase 1 — Lexer, Parser y AST (`flowrust-compiler`)
- [x] Lexer con soporte para bloques `{ }`, saltos de línea significativos como separadores opcionales de sentencia (sin `;` obligatorio), comentarios `#` / `//`, strings e interpolación `f"..."`.
- [x] Parser de tipos explícitos (`int`, `float`, `str`, `bool`, `list[T]`, `map[K, V]`, `Option[T]`, `Result[T, E]`, `Arc[T]`, `ref`, `mut`).
- [x] AST para `struct`, `entity`, `interface`, `fn`, `async fn`, `impl`, `mod` y atributos `@...`.
- [x] Reporte de errores sintácticos con línea/columna clara y validación E2E contra `examples/tasks_api/src/main.fr` (`flowrust check`).

## Fase 2 — Transpilador (Codegen) y CLI (`flowrust-cli`)
- [x] Generador de proyecto Cargo objetivo (`.rs` + `Cargo.toml`) en `.flowrust/generated/`.
- [x] Traducción de expresiones, control de flujo (`and`, `or`, `not`), `f"..."` → `format!(...)` y préstamos `ref` / `mut`.
- [x] Comandos CLI funcionales: `flowrust new`, `flowrust check`, `flowrust build`, `flowrust run`.

## Fase 3 — Capa ORM estilo SeaORM
- [x] Codegen de `entity` a `sea_orm::entity::prelude::*` (`Model`, `Column`, `Relation`, `ActiveModel`).
- [x] Soporte de relaciones `@has_many`, `@belongs_to` y claves `@primary_key`, `@unique`, `@nullable`, `@default`.
- [x] Integración de migraciones (`migrate_entities` automático + `flowrust migrate status` y `flowrust migrate sql`).

## Fase 4 — API Web, Validación y Mediator
- [x] Codegen de rutas `@group`, `@get`, `@post`, `@patch`, `@delete` hacia `axum::Router` (con `Path` y `Query`).
- [x] Generación automática de `Validatable` desde atributos de DTO (`@min_len`, `@max_len`, `@not_empty`, `@email`, `@range`) y método `validate()`.
- [x] Registro automático de `CommandHandler` y `QueryHandler` en `Mediator`.

## Fase 5 — Seguridad, JWT y Middlewares
- [x] Generación de guards `@require_role(...)` (uno o múltiples roles) y extracción automática de `AuthUser`.
- [x] Configuración declarativa de CORS, `RequestId` y `RateLimiter` sobre `tower-http` / `axum`.
- [x] Carga tipada de configuración y secretos desde variables de entorno (`AppConfig`).

## Fase 6 — Documentación Oficial y Landing Page
- [x] Compilar `specs/*.md` en sitio de documentación oficial (`docs/docs.html` + `flowrust docs`).
- [x] Landing page con ejemplos interactivos `.fr` → Rust (`docs/index.html`).

---

## Fase 7 — OpenAPI 3.1 y Swagger / Scalar UI Automáticos
- [x] Generador `openapi.rs` en `flowrust-compiler` desde el AST (`@group`, `@get`/`@post`/`@patch`/`@delete`, DTOs, validaciones y `AuthUser`).
- [x] Endpoints automáticos `/openapi.json` y `/docs` en `flowrust-runtime`.
- [x] Especificación `specs/06-openapi-and-docs.md`.

## Fase 8 — Sistema de Módulos (`import`), `enum`/`match` y Ergonomía del Lenguaje
- [x] Soporte de `import` multi-archivo (`src/entities/`, `src/routes/`) con detección de ciclos (`loader.rs`).
- [x] Declaraciones `enum` y expresión/sentencia `match`.
- [x] Literales de lista `[1, 2, 3]`, indexación `items[0]` y comando `flowrust fmt [--check]`.
- [x] Especificación `specs/07-modules-enums-and-fmt.md`.

## Fase 9 — Observabilidad (`tracing`), Healthchecks y `flowrust test`
- [x] Logging estructurado (`tracing` + `request_logging_middleware`) correlacionado con `x-request-id`.
- [x] Endpoints automáticos `/health/live` y `/health/ready` (ping a SeaORM).
- [x] Bloques `test "nombre" { ... }` en `.fr` y comando `flowrust test`.
- [x] Especificación `specs/08-observability-and-testing.md`.

## Fase 10 — Persistencia Avanzada: Paginación, Transacciones y Migraciones Incrementales
- [x] Tipos `PageQuery`, `Page[T]` y `paginate_select` en `flowrust-runtime` (con soporte en OpenAPI 3.1).
- [x] Historial `_flowrust_migrations` y comandos `flowrust migrate up` / `flowrust migrate down`.
- [x] Soporte ergonómico de transacciones (`run_in_tx`).
- [x] Especificación `specs/09-advanced-persistence.md`.

## Fase 11 — Ecosistema Cloud: PostgreSQL/MySQL, Background Jobs, SSE y Docker
- [x] Configuración de driver DB en `flowrust.toml` (`sqlite`, `postgres`, `mysql`).
- [x] Cola ligera de tareas en segundo plano (`JobQueue` / `BackgroundJob`) y streaming SSE (`SseChannel`).
- [x] Comando `flowrust dockerize` (`Dockerfile` multi-stage optimizado + `.dockerignore`).
- [x] Especificación `specs/10-cloud-jobs-and-docker.md`.

---

## Fase 12 — Source Maps y Typechecker Semántico Previo (`v0.2`)
- [x] `source_map.rs` en `flowrust-compiler`: mapeo de líneas Rust generadas a líneas exactas `.fr` y traducción de diagnósticos JSON de `rustc`.
- [x] `typecheck.rs` en `flowrust-compiler`: validación temprana de nombres duplicados, relaciones `@belongs_to`/`@has_many`, colisiones de rutas y `@require_role` sin `AuthUser`.
- [x] Especificación `specs/11-sourcemaps-and-typecheck.md`.

## Fase 13 — IDE / Language Server (LSP) y Extensión VS Code (`v0.2`)
- [x] Crate `flowrust-lsp` sobre `stdio` (JSON-RPC 2.0) con diagnósticos en vivo, autocompletado, hover y formateo/reorganización (`textDocument/formatting`).
- [x] Extensión VS Code (`editors/vscode/`) con gramática TextMate, configuración de lenguaje, formateo/reorganización e icono oficial de FlowRust.
- [x] Especificación `specs/12-lsp-and-vscode.md`.

## Fase 14 — Ecosistema Extendido (`Multipart`, WebSockets y Contenedores Live) (`v0.2`)
- [x] Subida de archivos (`UploadConfig`, `UploadedPayload`, `parse_multipart_parts`) y salas en tiempo real (`RealtimeHub`) en `flowrust-runtime`.
- [x] Suite de integración con contenedores (`docker-compose.test.yml` con PostgreSQL 16 y MySQL 8).
- [x] Especificación `specs/13-uploads-websockets-and-containers.md`.

## Fase 15 — FluentValidation Nativo (`validator` + `ValidationResult`) (`v0.3`)
- [x] Motor fluido en `flowrust-runtime` (`FluentValidator`, `ValidationResult`, `ValidationFailure`, `RuleBuilder`, `when`/`unless`, `must`, `with_message`) con acumulación de todos los errores en `422`.
- [x] Sintaxis nativa `validator NombreValidator for TargetDto { rule_for(campo)... }` en `flowrust-compiler` (`lexer`, `ast`, `parser`, `typecheck`, `codegen`).
- [x] Soporte en `flowrust-lsp`, gramática VS Code y ejemplo Vertical Slice (`examples/notes_vertical_slice`).
- [x] Especificación `specs/14-fluent-validation.md`.
