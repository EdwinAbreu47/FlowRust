# 24 — Sintaxis Moderna, Tipos Estándar y Ergonomía de Endpoints (`v1.0`)

## Estado de Implementación
- [x] Especificación de retornos con `:`, alias de tipos estándar, extractores cortos, `ApiResult`/`ok`/`created`/`no_content`, `get_or_404` y `Page.map`.
- [x] Retorno con `:` en `parser.rs` y extractores cortos + `get_or_404` + mapeo SQL ORM en `codegen.rs` (Fase 25).
- [x] `ApiResult<T>`, `ApiCreated<T>`, `ok`, `created`, `no_content`, `Page::map`, `DateTime` y `Uuid` en `flowrust-runtime` (Fase 25).

---

## Resumen

Para ofrecer una experiencia de escritura directa y moderna conservando 100% de compatibilidad con la sintaxis clásica:

1. **Retorno con `:` (alternativa a `->`):**
   ```flowrust
   fn saludar(nombre: string): string {
       return f"Hola {nombre}"
   }
   ```
2. **Tipos estándar y alias modernos:**
   - `string` → `String`
   - `long` → `i64`
   - `double` / `decimal` / `number` → `f64`
   - `byte` → `u8`
   - `void` → `()`
   - `List[T]` / `Array[T]` → `Vec<T>`
   - `Dictionary[K, V]` / `Dict[K, V]` / `Map[K, V]` → `HashMap<K, V>`
   - `DateTime` → `DateTime<Utc>`
   - `Guid` / `Uuid` → `Uuid`
3. **Extractores cortos, `ApiResult[T]`, `get_or_404` y `Page.map`:**
   ```flowrust
   @get("/{id}")
   async fn get_note(state: AppState, id: Path[long]): ApiResult[NoteResponseDto] {
       let note = Note.get_or_404(state.db, id).await?
       return ok(to_note_response(note))
   }
   ```
