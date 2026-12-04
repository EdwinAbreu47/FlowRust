# 16 — Typechecker Semántico Profundo

## Estado de Implementación
- [x] Especificación de inferencia local y validación de expresiones, retornos y `match`.
- [x] Tabla de símbolos (`TypeEnv`), scopes léxicos e inferencia en `crates/flowrust-compiler/src/typecheck.rs` (Fase 17).

---

## Resumen

Además de las validaciones estructurales iniciales (duplicados, relaciones SeaORM, colisiones HTTP, `@require_role` y `validator`), `typecheck::check_program` ejecuta un análisis semántico profundo sobre cuerpos de funciones, `impl` y rutas antes de invocar a `rustc`:

1. **Verificación de `let` y `return`:** Detecta incompatibilidades entre el tipo anotado o de retorno (`int`, `float`, `str`, `bool`) y el tipo inferido de la expresión.
2. **Acceso a campos (`expr.campo`):** Verifica que el campo exista en el `struct` o `entity` objetivo.
3. **Aridad de llamadas locales:** Valida el número de argumentos al invocar funciones declaradas en el proyecto.
4. **Exhaustividad de `match` sobre `enum`:** Advierte si faltan variantes por cubrir cuando no existe un brazo comodín `_`.
5. **Condiciones y operadores:** Valida que `if` y `not` reciban expresiones `bool` y que las operaciones aritméticas operen sobre tipos compatibles.
