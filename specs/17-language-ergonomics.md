# 17 — Ergonomía del Lenguaje `.fr`

## Estado de Implementación
- [x] Especificación de azúcar sintáctico retrocompatible.
- [x] Coerción automática de literales `str`, auto-`.as_ref()` para `Arc[DatabaseConnection]` y constructores ergonómicos `*ActiveModel` en `codegen.rs` (Fase 18).

---

## Resumen

Para acercar la fluidez de `.fr` a lenguajes modernos manteniendo 100% de compatibilidad con la sintaxis explícita:

1. **Coerción automática de literales `str`:** En campos `str` de `struct`, variables `let x: str = "..."` y retornos `-> str`, el compilador emite `.to_string()` automáticamente sobre literales de texto.
2. **Auto-préstamo de `Arc[DatabaseConnection]`:** En llamadas SeaORM (`insert`, `update`, `delete`, `save`, `all`, `one`, `exec`, `count`, `paginate`, `paginate_select`), pasar `self.db` o `state.db` emite `.as_ref()` automáticamente.
3. **Constructores ergonómicos de `*ActiveModel`:** En `NombreActiveModel { campo: valor }`, los campos se envuelven automáticamente en `Set(valor)` (si no usan ya `Set`/`Unchanged`/`NotSet`) y se añade `..Default::default()` cuando se omite el *spread*.

```flowrust
let model = NoteActiveModel {
    title: cmd.title,
    content: cmd.content,
    archived: false,
    owner_id: cmd.owner_id,
}
let saved = model.insert(self.db).await?
```
