# 08 — Observabilidad (`tracing`), Healthchecks y `flowrust test`

## Estado de Implementación
- [x] Especificación de logging estructurado, `/health/live`, `/health/ready` y `test "..."`.
- [x] `request_logging_middleware` y `health_router` en `flowrust-runtime` (Fase 9).
- [x] Bloques `test "..." { ... }` en `flowrust-compiler` y comando `flowrust test` en `flowrust-cli` (Fase 9).

---

## Resumen

FlowRust integra observabilidad y pruebas nativas sin configuración adicional:
1. **Logging estructurado (`request_logging_middleware`):** Registra cada petición vía `tracing::info!` incluyendo `request_id` (`x-request-id`), `method`, `path`, `status` y `latency_ms`.
2. **Healthchecks estándar (`health_router`):**
   - `GET /health/live` → `200 OK` (`{ "status": "alive" }`).
   - `GET /health/ready` → verifica conectividad real con la base de datos (`db.ping().await`) y responde `200 OK` o `503 Service Unavailable`.
3. **Pruebas nativas en `.fr` (`test "..." { ... }` + `flowrust test`):** Permiten escribir pruebas unitarias e de integración directamente en archivos `.fr` usando `assert(...)` y `assert_eq(...)`.

---

## Sintaxis y Ejemplo (`.fr`)

```flowrust
test "create task dto rejects short titles" {
    let invalid = CreateTaskDto { title: "ab".to_string() }
    assert(invalid.validate().is_err())

    let valid = CreateTaskDto { title: "Deploy FlowRust".to_string() }
    assert(valid.validate().is_ok())
}
```

Ejecución desde CLI:

```powershell
flowrust test src/main.fr
```

---

## Mapeo a Rust

```rust
#[cfg(test)]
mod flowrust_tests {
    use super::*;

    #[tokio::test]
    async fn test_create_task_dto_rejects_short_titles() {
        let invalid = CreateTaskDto { title: "ab".to_string() };
        assert!(invalid.validate().is_err());

        let valid = CreateTaskDto { title: "Deploy FlowRust".to_string() };
        assert!(valid.validate().is_ok());
    }
}
```
