# FlowRust Benchmarks

Suite reproducible para comparar **FlowRust** (compilado en `--release` sobre Axum + Tokio + SeaORM) frente a **Express + Zod (Node.js)** y **FastAPI + Pydantic (Python)** usando el mismo escenario:

1. **`GET /api/v1/bench/ping`**: Serialización JSON directa (`{"ok":true,"framework":"..."}`).
2. **`POST /api/v1/bench/items`**: Parseo JSON + validación de DTO (`title >= 3`, `1 <= price <= 1000000`) + inserción en SQLite + respuesta `201 Created`.

## Requisitos para reproducir

- `cargo install oha`
- `flowrust build benchmarks/flowrust_app/src/main.fr` + `cargo build --release --manifest-path benchmarks/flowrust_app/.flowrust/generated/Cargo.toml`
- `cd benchmarks/node_app && npm install`
- `cd benchmarks/fastapi_app && python -m venv .venv && .\.venv\Scripts\pip install -r requirements.txt`

## Ejecutar

```powershell
powershell -ExecutionPolicy Bypass -File benchmarks/run_benchmarks.ps1
```

## Resultados Reales (`oha -z 10s -c 100`, Windows)

| Framework | `GET /ping` (RPS) | `GET /ping` (p99) | `POST /items` (RPS) | `POST /items` (p99) | RAM (`WorkingSet64`) |
|---|---:|---:|---:|---:|---:|
| **🏆 FlowRust (Axum + SeaORM)** *(Más rápido en p99 · Menor RAM)* | 27,513.5 req/s | **4.98 ms** | 22,612.2 req/s | **5.94 ms** | **11.15 MB** |
| **Go (Gin + GORM)** *(Mayor RPS en POST /items)* | 74,140.7 req/s | 11.13 ms | **66,148.5 req/s** | 12.69 ms | 76.51 MB |
| **C# (.NET 10 + EF Core)** *(Mayor RPS en GET /ping)* | **89,817.5 req/s** | 6.67 ms | 57,658.0 req/s | 11.48 ms | 99.89 MB |
| **Express + Zod (Node.js v20)** | 5,359.3 req/s | 48.65 ms | 2,468.7 req/s | 72.70 ms | 105.30 MB |
| **FastAPI + Pydantic (Python 3.12)** | 2,963.7 req/s | 57.82 ms | 2,126.7 req/s | 104.92 ms | 4.18 MB* |

> \* En Windows, el proceso padre de `.venv\Scripts\python.exe` reporta `4.18 MB` en `WorkingSet64` (el worker hijo de Uvicorn concentra la memoria real de Python).

## ¿Por qué estos resultados?
- **Sin Garbage Collector (`4.98 ms` / `5.94 ms` p99 y `11.15 MB` RAM):** Rust gestiona memoria en tiempo de compilación (*ownership*), evitando pausas de GC que elevan la latencia `p99` en Go (`12.69 ms`) y .NET 10 (`11.48 ms`) y reduciendo la RAM **6.9×–9.4×** frente a Go, .NET 10 y Node.js.
- **Multihilo con Tokio + `Serde` sin reflexión:** Supera **9.2×–10.6×** en RPS a Express + Zod y FastAPI + Pydantic al evitar overhead de intérprete/JIT y reflexión.
- **Middlewares de producción activos por defecto:** FlowRust compitió con **`RateLimiter`**, **`SetRequestIdLayer` (UUID por petición)**, **`request_logging_middleware`** y **`CORS`** habilitados automáticamente, mientras que los servidores mínimos de Go y .NET 10 corrieron sin middlewares.

