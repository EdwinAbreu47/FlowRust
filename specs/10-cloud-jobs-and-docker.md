# 10 — Ecosistema Cloud (`JobQueue`, SSE, Drivers DB y `flowrust dockerize`)

## Estado de Implementación
- [x] Especificación de trabajos en segundo plano, Server-Sent Events, drivers DB y Docker.
- [x] `BackgroundJob`, `JobQueue`, `SseChannel` y `SseSender` en `flowrust-runtime` (Fase 11).
- [x] Selección de `database_driver` en `flowrust.toml` y comando `flowrust dockerize` en `flowrust-cli` (Fase 11).

---

## Resumen

Para entornos *cloud-native* y cargas asíncronas, FlowRust incluye:
1. **`JobQueue` (`BackgroundJob`):** Cola asíncrona en memoria sobre `tokio::sync::mpsc` para ejecutar tareas fuera del ciclo de respuesta HTTP (envío de correos, auditoría, webhooks) con trazabilidad vía `tracing`.
2. **Server-Sent Events (`SseChannel` / `SseSender`):** Streaming en tiempo real sobre `axum::response::sse::Sse` con *keep-alive* automático.
3. **Drivers de Base de Datos (`flowrust.toml`):** Permite elegir `"sqlite"`, `"postgres"` o `"mysql"` en `database_driver` para generar el `Cargo.toml` con el driver `sqlx-*` correspondiente.
4. **Empaquetado Docker (`flowrust dockerize`):** Genera un `Dockerfile` *multi-stage* con usuario no-root (`flowrust`) y `HEALTHCHECK` integrado sobre `/health/live`, más `.dockerignore`.

---

## Ejemplo de Uso

En `flowrust.toml`:

```toml
[project]
name = "mi_api"
version = "0.1.0"
entry = "src/main.fr"
database_driver = "postgres"
```

Generación de imagen:

```powershell
flowrust build src/main.fr
flowrust dockerize .
docker build -t mi-api:latest .
```
