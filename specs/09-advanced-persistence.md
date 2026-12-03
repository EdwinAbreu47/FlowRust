# 09 — Persistencia Avanzada (`Page[T]`, Transacciones y Migraciones Incrementales)

## Estado de Implementación
- [x] Especificación de `PageQuery`, `Page[T]`, `run_in_tx` y migraciones incrementales `_flowrust_migrations`.
- [x] `PageQuery`, `Page<T>`, `paginate_select`, `run_in_tx` y `Migrator` en `flowrust-runtime` (Fase 10).
- [x] Comandos `flowrust migrate up` y `flowrust migrate down` en `flowrust-cli` + soporte `Page[T]` en OpenAPI 3.1 (Fase 10).

---

## Resumen

Para cargas de producción, FlowRust provee:
1. **Paginación tipada (`PageQuery` y `Page[T]`):**
   - `PageQuery` extrae `?page=1&per_page=20` desde `Query[PageQuery]` (con límites seguros `1..=100`).
   - `Page[T]` responde `{ items, total, page, per_page, total_pages }` y se documenta automáticamente en OpenAPI 3.1.
2. **Transacciones (`run_in_tx`):**
   - Envuelve múltiples operaciones SeaORM con commit o rollback automático ante cualquier `Err(ApiError)`.
3. **Migraciones incrementales (`_flowrust_migrations`):**
   - Registra cada migración aplicada con su marca temporal y permite avanzar (`flowrust migrate up`) o revertir (`flowrust migrate down`) de forma idempotente.

---

## Sintaxis y Ejemplo (`.fr` y CLI)

```flowrust
@get("/")
async fn list_tasks_paged(
    State(ref state): State[AppState],
    Query(q): Query[PageQuery]
) -> Result[Json[Page[TaskModel]], ApiError] {
    let page = paginate_select(Task.find(), state.db.as_ref(), ref q).await?
    return Ok(Json(page))
}
```

Comandos CLI de migración:

```powershell
flowrust migrate up src/main.fr --database-url sqlite://app.db?mode=rwc
flowrust migrate down src/main.fr --database-url sqlite://app.db?mode=rwc
```
