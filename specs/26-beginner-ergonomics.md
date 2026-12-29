# 26 — Ergonomía Estilo .NET / C# para Principiantes (`v0.1.14`)

## Estado de Implementación
- [x] Tipos anulables `T?` (`string?`, `long?`, `User?`) y operador null-coalescing `??` en lexer/parser/typechecker/codegen.
- [x] Parámetro `in` opcional y auto-préstamo (`ref`) en llamadas a funciones y helpers del runtime.
- [x] Alias `DbContext` / `Db` para `Arc[DatabaseConnection]`.
- [x] Helpers `OptionExt` (`or_not_found`, `or_unauthorized`, `or_bad_request`, `or_forbidden`, `or_conflict`) y `VecExt` (`select`, `where_items`) estilo LINQ en `flowrust-runtime`.
- [x] Métodos directos `Entity.list_all(db)` y `Entity.delete_id(db, id)` en `codegen.rs`.
- [x] Plantilla `flowrust new mi_api --template beginner` y ejemplo `examples/hello_crud/src/main.fr`.

---

## Resumen

Para que cualquier desarrollador (especialmente con base en **C# / .NET**, TypeScript o Python) pueda empezar en minutos sin perder la seguridad ni compatibilidad con el código existente:

1. **Tipos anulables `T?` y operador `??`:**
   ```flowrust
   struct NoteResponseDto {
       id: long
       title: string
       summary: string?
   }

   let texto = note.summary ?? "Sin resumen"
   ```
2. **Llamadas sin `ref` obligatorio (auto-préstamo estilo C#):**
   - Si una función recibe `ref` o `in` (`fn validar(in texto: string)`), puedes llamarla simplemente como `validar(dto.texto)` o `hash_password(dto.password)?`.
   - Escribir `ref` explícito (`hash_password(ref dto.password)?`) sigue siendo 100% válido.
3. **Alias `DbContext` (como EF Core):**
   - En lugar de `Arc[DatabaseConnection]`, puedes escribir `db: DbContext` (o `Db`).
4. **Helpers fluidos en `Option` y `List` (estilo LINQ):**
   - `.or_not_found("...")?`, `.or_unauthorized("...")?`, `.or_bad_request("...")?` evitan `if found.is_none() { ... } found.unwrap()`.
   - `.select(|x| ...)` y `.where_items(|x| ...)` evitan `.into_iter().map(...).collect()`.
5. **CRUD directo en entidades:**
   - `Note.list_all(state.db).await?`, `Note.get_or_404(state.db, id).await?` y `Note.delete_id(state.db, id).await?`.
