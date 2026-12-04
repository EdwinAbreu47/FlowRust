# 19 — Loop Suscriptor en `RedisRealtimeBackend` (`v0.6`)

## Estado de Implementación
- [x] Especificación de sincronización bidireccional multi-nodo sobre Redis Pub/Sub.
- [x] `RedisRealtimeBackend::start_listener()` y suscripción automática en `connect()` (`crates/flowrust-runtime/src/ws.rs`) (Fase 20).

---

## Resumen

Para completar la comunicación bidireccional entre múltiples instancias de FlowRust:

1. Al conectar `RedisRealtimeBackend::connect(redis_url, channel, capacity)` dentro de un runtime Tokio activo, se inicia automáticamente `start_listener()`.
2. El *listener* abre `client.get_async_pubsub()`, se suscribe al canal configurado (`REALTIME_CHANNEL`) y consume el *stream* `into_on_message()`.
3. Cada `RealtimeMessage` recibido desde Redis se deserializa y se reenvía al `broadcast::Sender` local, con reconexión y trazabilidad vía `tracing::warn!`.
