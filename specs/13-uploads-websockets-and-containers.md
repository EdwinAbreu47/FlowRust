# 13 — Subida de Archivos (`uploads`), Salas en Tiempo Real (`ws`) y Contenedores Live

## Estado de Implementación
- [x] Especificación de `UploadedPayload`, `RealtimeHub` y pruebas con contenedores.
- [x] `UploadConfig`, `UploadedPayload`, `parse_multipart_parts` y `RealtimeHub` en `flowrust-runtime` (Fase 14).
- [x] Suite reproducible `docker-compose.test.yml` con PostgreSQL 16 y MySQL 8 (Fase 14).

---

## Resumen

Para aplicaciones interactivas y despliegues multi-base de datos:
1. **Subida de Archivos y Multipart (`uploads.rs`):**
   - `UploadConfig` fija el límite máximo de bytes (`max_bytes`) y tipos MIME permitidos (`allowed_content_types`).
   - `UploadedPayload` valida el request automáticamente y `parse_multipart_parts` extrae campos y archivos (`name`, `filename`, `content_type`, `data`).
2. **Salas en Tiempo Real / WebSockets (`ws.rs`):**
   - `RealtimeHub` y `RealtimeMessage` proveen pub/sub multi-suscriptor sobre `tokio::sync::broadcast` para salas y notificaciones en vivo.
3. **Contenedores Live (`docker-compose.test.yml`):**
   - Levanta **PostgreSQL 16** y **MySQL 8.0** con `healthcheck` para ejecutar `flowrust migrate up` y pruebas E2E en vivo:
     ```powershell
     docker compose -f docker-compose.test.yml up -d
     flowrust migrate up examples/tasks_api/src/main.fr --database-url postgres://flowrust:flowrust_dev_password@localhost:5432/flowrust_test
     ```
