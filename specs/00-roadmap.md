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
- [x] Parser de tipos explícitos (`long`/`int`, `double`/`float`, `string`/`str`, `bool`, `byte`, `void`, `List[T]`/`list[T]`, `Dictionary[K, V]`/`map[K, V]`, `DateTime`, `Guid`, `Option[T]`, `Result[T, E]`, `Arc[T]`, `ref`, `mut`) y retornos con `:` o `->`.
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

---

## Fase 16 — LSP Multi-archivo, Go-to-Definition y Rename (`v0.4`)
- [x] `LoadedProject` y `load_project_with_overrides` en `loader.rs` para resolver `import`s con buffers en memoria.
- [x] Diagnósticos, autocompletado y hover multi-archivo en `flowrust-lsp` (`compute_diagnostics_for_uri`, `compute_completions_with_state`, `compute_hover_with_state`).
- [x] `textDocument/definition` (`F12`) y `textDocument/rename` (`F2`) en `flowrust-lsp` y `editors/vscode/extension.js`.
- [x] Especificación `specs/15-lsp-multifile-and-navigation.md`.

## Fase 17 — Typechecker Semántico Profundo (`v0.4`)
- [x] Tabla de símbolos (`TypeEnv`) y scopes léxicos en `crates/flowrust-compiler/src/typecheck.rs`.
- [x] Validación temprana de tipos en `let`, `return`, acceso a campos `expr.campo`, aridad de llamadas, condiciones `if`/`not` y exhaustividad de `match` sobre `enum`.
- [x] Especificación `specs/16-deep-typechecker.md`.

## Fase 18 — Ergonomía del Lenguaje `.fr` (`v0.4`)
- [x] Coerción automática de literales `"..."` → `.to_string()` en campos `str`, `let x: str` y retornos `-> str`.
- [x] Auto-`.as_ref()` para `self.db` / `state.db` (`Arc[DatabaseConnection]`) en llamadas SeaORM y `paginate_select`.
- [x] Constructores ergonómicos de `*ActiveModel` con `Set(...)` y `..Default::default()` implícitos.
- [x] Especificación `specs/17-language-ergonomics.md`.

## Fase 19 — Primitivas Cloud Persistentes y Distribuidas (`v0.5`)
- [x] `DatabaseJobStore` persistente en tabla `_flowrust_jobs` sobre SeaORM con estados y reintentos (`crates/flowrust-runtime/src/jobs.rs`).
- [x] `RealtimeBackend` extensible y `RedisRealtimeBackend` bajo feature flag `redis-pubsub` (`crates/flowrust-runtime/src/ws.rs`).
- [x] Especificación `specs/18-distributed-cloud-primitives.md`.

---

## Fase 20 — Loop Suscriptor en `RedisRealtimeBackend` (`v0.6`)
- [x] Tarea en segundo plano `start_listener()` sobre `get_async_pubsub()` consumiendo `into_on_message()` y reenviando al `broadcast::Sender` local (`ws.rs`).
- [x] Especificación `specs/19-redis-pubsub-subscriber.md`.

## Fase 21 — Cableado Declarativo en `AppState` y `flowrust.toml` (`v0.6`)
- [x] Campos `redis_url` y `realtime_channel` en `AppConfig` (`crates/flowrust-runtime/src/config.rs`).
- [x] `CodegenConfig` en `codegen.rs` y lectura de `jobs_backend` / `realtime_backend` en `flowrust-cli` para inyectar `jobs` y `realtime` en `AppState`.
- [x] Especificación `specs/20-declarative-cloud-wiring.md`.

## Fase 22 — Suite E2E Automatizada en CI (`v0.6`)
- [x] Workflow `.github/workflows/ci.yml` (`workspace-checks`, `examples-e2e` y `live-databases` con PostgreSQL 16 y MySQL 8).
- [x] Especificación `specs/21-ci-e2e-suite.md`.

## Fase 23 — Empaquetado `.vsix` y Releases Binarios (`v1.0`)
- [x] `.vscodeignore` en `editors/vscode/` y workflow `.github/workflows/release.yml` para binarios multiplataforma + `.vsix`.
- [x] Especificación `specs/22-packaging-and-distribution.md`.

## Fase 24 — Interoperabilidad con Crates Externos (`[dependencies]` + `use`) (`v1.0`)
- [x] `TokenKind::Use`, `Item::Use(String)` y emisión deduplicada en `flowrust-compiler`.
- [x] Lectura e inyección de `[dependencies]` desde `flowrust.toml` hacia el `Cargo.toml` generado en `flowrust-cli`.
- [x] Especificación `specs/23-external-crates-interop.md`.

## Fase 25 — Sintaxis Moderna, Tipos Estándar y Ergonomía de Endpoints (`v1.0`)
- [x] Retorno con `:` opcional en `parser.rs` (alternativa a `->`), extractores cortos (`state: AppState`, `id: Path[T]`, `q: Query[T]`, `dto: Validated[T]`) y `Entity.get_or_404(db, id)` en `codegen.rs`.
- [x] Tipos estándar (`string`, `double`, `decimal`, `number`, `long`, `byte`, `void`, `List[T]`, `Array[T]`, `Dictionary[K, V]`, `Dict[K, V]`, `Map[K, V]`, `DateTime`, `Guid`/`Uuid`) en `codegen.rs` (incluyendo SQL ORM), `typecheck.rs`, `openapi.rs` y `flowrust-lsp`.
- [x] `ApiResult[T]`, `ApiCreated[T]`, `ok()`, `created()`, `no_content()` y `Page.map(...)` en `flowrust-runtime`.
- [x] Especificación `specs/24-modern-syntax-sugar.md`.

## Fase 26 — LSP Inteligente, Coerción de Listas, Relaciones ORM, `@cron` y Seeders (`v0.1.2` / VS Code `v0.3.2`)
- [x] `flowrust-lsp` + VS Code `v0.3.2`: dot-completion (`dto.` / `Note.`), `textDocument/signatureHelp`, `textDocument/inlayHint` y comando `FlowRust: Restart LSP Server`.
- [x] Coerción automática de listas de strings (`["member"]`) en `codegen.rs` e `issue_token`.
- [x] Helpers ORM generados (`find_with_<rel>` y `model.<rel>(db)`) para `@belongs_to` y `@has_many`.
- [x] Scheduler nativo `@cron("*/5 * * * *")` en `flowrust-runtime::cron` y `codegen.rs`, más seeders `@seeder` con `flowrust db seed`.
- [x] Especificación `specs/25-lsp-ergonomics-cron-seeders.md`.
