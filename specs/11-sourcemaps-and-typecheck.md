# 11 — Source Maps y Typechecker Semántico Previo

## Estado de Implementación
- [x] Especificación de `SourceMap` y `typecheck`.
- [x] `source_map.rs` y `translate_cargo_json_errors` integrados en `flowrust build` (Fase 12).
- [x] `typecheck.rs` integrado en `flowrust check`, `flowrust build` y `flowrust test` (Fase 12).

---

## Resumen

Para ofrecer una experiencia de depuración de primer nivel sin obligar al desarrollador a leer archivos Rust generados:
1. **Typechecker Semántico Previo (`typecheck::check_program`):**
   - Detecta errores antes de invocar a `rustc`:
     - Nombres duplicados de `entity`, `struct`, `enum` e `interface`.
     - Relaciones `@has_many` / `@belongs_to` que apuntan a una entidad inexistente.
     - Colisiones de rutas HTTP (`GET /api/v1/tasks` duplicado).
     - Uso de `@require_role(...)` en un handler sin parámetro `AuthUser`.
2. **Source Maps (`source_map::SourceMap`):**
   - Alinea cada símbolo y función emitida en `.rs` con su línea y columna original en `.fr`.
   - `flowrust build` invoca `cargo build --message-format=json` y traduce cualquier error de `rustc` a `[archivo.fr:línea:col (cerca de 'simbolo', rust línea N)] mensaje`.
