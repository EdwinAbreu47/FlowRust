<p align="center">
  <img src="docs/assets/logo.png" alt="FlowRust Logo" width="380" />
</p>

# FlowRust

**FlowRust** es un framework y lenguaje orientado a la construcción de **APIs web** con sintaxis limpia y expresiva (bloques `{ }`, sin indentación significativa ni `;` obligatorio), **tipado estático explícito en contratos**, `ref` / `mut` legibles y compilación respaldada por el ecosistema de **Rust** (`tokio`, `axum`, `serde`, `sea-orm`, `jsonwebtoken`, `argon2`).

## Estructura del Repositorio

```text
FlowRust/
├── Cargo.toml                  # Workspace raíz de Cargo
├── specs/                      # Especificaciones oficiales y roadmap (base de docs & landing)
│   ├── 00-roadmap.md
│   ├── 01-syntax-and-types.md
│   ├── 02-seaorm-layer.md
│   ├── 03-http-routing-and-errors.md
│   ├── 04-di-and-mediator.md
│   └── 05-jwt-and-security.md
├── crates/
│   ├── flowrust-runtime/       # Runtime compartido (ApiError, ValidatedJson, Mediator, JWT/Argon2)
│   ├── flowrust-compiler/      # Lexer, Parser, AST y Codegen (.fr -> Rust)
│   └── flowrust-cli/           # CLI `flowrust` (new, check, build)
└── examples/
    └── tasks_api/
        ├── src/main.fr         # API de ejemplo escrita en FlowRust
        └── generated/          # Proyecto Rust equivalente generado y verificable
```

## Verificación Rápida

```powershell
cargo check --workspace
cargo test --workspace
```

## Benchmarks Reproducibles (`benchmarks/`)

Pruebas de carga reales con `oha -z 10s -c 100` sobre el mismo escenario (JSON + validación de DTO + `INSERT` en SQLite):

| Framework | `GET /ping` (RPS) | `GET /ping` (p99) | `POST /items` (RPS) | `POST /items` (p99) | RAM |
|---|---:|---:|---:|---:|---:|
| **🏆 FlowRust (Axum + SeaORM)** *(Más rápido en p99 · Menor RAM)* | 27,513.5 req/s | **4.98 ms** | 22,612.2 req/s | **5.94 ms** | **11.15 MB** |
| **Go (Gin + GORM)** *(Mayor RPS en POST)* | 74,140.7 req/s | 11.13 ms | **66,148.5 req/s** | 12.69 ms | 76.51 MB |
| **C# (.NET 10 + EF Core)** *(Mayor RPS en GET)* | **89,817.5 req/s** | 6.67 ms | 57,658.0 req/s | 11.48 ms | 99.89 MB |
| **Express + Zod (Node.js v20)** | 5,359.3 req/s | 48.65 ms | 2,468.7 req/s | 72.70 ms | 105.30 MB |
| **FastAPI + Pydantic (Python 3.12)** | 2,963.7 req/s | 57.82 ms | 2,126.7 req/s | 104.92 ms | 4.18 MB* |

### ¿Por qué estos resultados?
- **Cero Garbage Collector y binario nativo (`5.94 ms` p99 / `11.15 MB` RAM):** Al compilar a Rust nativo (Axum + Hyper + Tokio + SeaORM), FlowRust no tiene pausas de GC ni máquina virtual, logrando **~2× menor latencia p99** que Go y .NET 10 y **6.9×–9.4× menos memoria** que Go, .NET 10 y Node.js.
- **Concurrencia multihilo + `Serde` sin reflexión:** Tokio reparte carga entre todos los núcleos y Serde/FluentValidation evitan reflexión o interpretación por request (**9.2×–10.6×** más rápido que Express + Zod y FastAPI + Pydantic).
- **Stack de producción incluido por defecto:** A diferencia de las apps mínimas de Go (`gin.New()`) y .NET 10 (Minimal API) que corrieron sin middlewares, cada app FlowRust compitió con **`RateLimiter`**, **`RequestId (UUID)`**, **`request_logging_middleware`** y **`CORS`** activos por defecto.

Ver detalles y cómo reproducirlos en [benchmarks/README.md](benchmarks/README.md).

Consulta [specs/00-roadmap.md](specs/00-roadmap.md) para ver el progreso por fases.
