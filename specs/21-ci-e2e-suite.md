# 21 — Suite E2E Automatizada en CI (`v0.6`)

## Estado de Implementación
- [x] Especificación de pipeline CI multi-job.
- [x] Workflow `.github/workflows/ci.yml` con pruebas de workspace, ejemplos y bases de datos vivas (Fase 22).

---

## Resumen

El pipeline `.github/workflows/ci.yml` valida cada `push` y `pull_request` mediante tres *jobs*:

1. **`workspace-checks`:** `cargo check --workspace`, `cargo check -p flowrust-runtime --features redis-pubsub` y `cargo test --workspace`.
2. **`examples-e2e`:** Verifica formato (`flowrust fmt --check`), sintaxis/semántica (`flowrust check`) y pruebas nativas (`flowrust test`) sobre `examples/tasks_api` y `examples/notes_vertical_slice`.
3. **`live-databases`:** Levanta contenedores **PostgreSQL 16** y **MySQL 8** y ejecuta `flowrust migrate up` en vivo sobre ambos motores.
