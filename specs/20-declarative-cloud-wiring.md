# 20 — Cableado Declarativo de `DatabaseJobStore` y `RedisRealtimeBackend` (`v0.6`)

## Estado de Implementación
- [x] Especificación de `jobs_backend` y `realtime_backend` en `flowrust.toml`.
- [x] `AppConfig.redis_url` / `realtime_channel` en `flowrust-runtime` (`config.rs`) (Fase 21).
- [x] `CodegenConfig` en `flowrust-compiler` (`codegen.rs`) y lectura desde `flowrust-cli` (Fase 21).

---

## Resumen

Sin necesidad de escribir código Rust manual en `main.rs`, `flowrust.toml` permite habilitar backends persistentes y distribuidos directamente en `AppState`:

```toml
[project]
name = "mi_api"
version = "0.1.0"
entry = "src/main.fr"
database_driver = "postgres"
jobs_backend = "database"
realtime_backend = "redis"
```

- **`jobs_backend = "database"`:** Inyecta `pub jobs: DatabaseJobStore` en `AppState` y ejecuta `jobs.ensure_table().await?` al arranque.
- **`realtime_backend = "redis"`:** Habilita `--features redis-pubsub` en el `Cargo.toml` generado, inyecta `pub realtime: RealtimeHub` en `AppState` y conecta `RedisRealtimeBackend` usando `REDIS_URL` y `REALTIME_CHANNEL` (con respaldo en memoria en desarrollo si `REDIS_URL` no está definido).
