# 18 — Primitivas Cloud Persistentes y Distribuidas (`v0.5`)

## Estado de Implementación
- [x] Especificación de `DatabaseJobStore` y `RealtimeBackend` con soporte Redis opcional.
- [x] `DatabaseJobStore` (`_flowrust_jobs`) en `crates/flowrust-runtime/src/jobs.rs` (Fase 19).
- [x] `RealtimeBackend` y `RedisRealtimeBackend` (`--features redis-pubsub`) en `crates/flowrust-runtime/src/ws.rs` (Fase 19).

---

## Resumen

Para escalar FlowRust a entornos multi-instancia sin perder trabajos ni mensajes en tiempo real:

1. **`DatabaseJobStore` (`jobs.rs`):**
   - Persiste trabajos en la tabla `_flowrust_jobs` sobre `sea-orm` (`SQLite`, `PostgreSQL`, `MySQL`).
   - Soporta estados `pending`, `running`, `completed`, `failed` y reintentos automáticos hasta `max_attempts`.
2. **`RealtimeBackend` y `RedisRealtimeBackend` (`ws.rs`):**
   - `RealtimeHub` delega en el trait `RealtimeBackend` (por defecto `InMemoryRealtimeBackend` sobre `tokio::sync::broadcast`).
   - Activando el feature flag `redis-pubsub` en `flowrust-runtime`, `RedisRealtimeBackend::connect(redis_url, channel, capacity)` publica eventos a través de **Redis Pub/Sub**.
