# 01 — Sintaxis, Bloques y Sistema de Tipos

## Estado de Implementación
- [x] Especificación de sintaxis, operadores y tabla de tipos base.
- [x] Lexer y tokenizador en `flowrust-compiler` (Fase 1).
- [x] Parser de declaraciones de tipos, funciones y préstamos (Fase 1).
- [x] Codegen de tipos y expresiones a Rust (Fase 2).

---

## Resumen

FlowRust adopta una sintaxis limpia, expresiva y de alta legibilidad, **sin indentación significativa**: los bloques se delimitan con llaves `{ }` y el punto y coma `;` al final de cada sentencia es **opcional** (el salto de línea termina la sentencia cuando la expresión está completa).

Los **contratos** (`struct`, `entity`, `interface`, firmas de `fn` / `async fn`, DTOs) requieren **tipado estático explícito**, mientras que las variables locales admiten inferencia segura (`let x = 42`).

---

## Sintaxis y Ejemplo (`.fr`)

```flowrust
struct UserProfile {
    id: long
    username: string
    email: Option[string]
    tags: List[string]
}

fn format_greeting(ref user: UserProfile, active: bool): string {
    if not active {
        return f"Usuario inactivo: {user.username}"
    }
    let prefix = "Hola"
    return f"{prefix}, {user.username}!"
}

fn append_tag(mut tags: List[string], tag: string): void {
    if not tags.contains(ref tag) {
        tags.push(tag)
    }
}
```

---

## Reglas Semánticas

1. **Bloques y fin de sentencia:**
   - Todo bloque (`fn`, `if`, `else`, `for`, `while`, `match`, `struct`, `entity`, `interface`) usa `{ }`.
   - No se requiere `;` al final de línea; si una sentencia continúa en la siguiente línea (por ejemplo tras `.` o dentro de `(...)` / `[...]`), el parser la une automáticamente.
2. **Operadores legibles:**
   - Lógicos: `and` (`&&`), `or` (`||`), `not` (`!`).
   - Interpolación de cadenas: `f"texto {expr}"` se compila a `format!("texto {}", expr)`.
   - Comentarios: `# comentario` o `// comentario`.
3. **Préstamos y mutabilidad explícitos:**
   - Por defecto los parámetros se pasan por valor (movimiento).
   - `ref x: T` indica préstamo inmutable (`&T`, o `&str` cuando `T` es `str` en parámetros de solo lectura).
   - `mut x: T` indica préstamo mutable (`&mut T`) en parámetros, o variable local mutable (`let mut x = ...`).
   - `Arc[T]` permite compartir estado inmutable entre tareas `async` de `tokio` / `axum`.
4. **Inferencia local:**
   - `let nombre = expr` infiere el tipo; `let nombre: Tipo = expr` lo fija explícitamente.
5. **Acceso estático unificado con `.`:**
   - Para mejorar la legibilidad, FlowRust permite usar `.` en lugar de `::` sobre tipos, entidades y enums (`Mediator.new()`, `Task.find()`, `TaskColumn.OwnerId`, `ApiError.validation(...)`, `StatusCode.CREATED`, `Default.default()`). El compilador lo traduce automáticamente a `::` en Rust, manteniendo `::` también válido por compatibilidad.

---

## Tabla de Mapeo a Rust

| Tipo en FlowRust | Tipo en Rust | Notas |
| :--- | :--- | :--- |
| `long` / `int` | `i64` | Entero con signo de 64 bits (alineado con IDs SQL/JSON) |
| `double` / `decimal` / `float` | `f64` | Flotante de 64 bits |
| `byte` | `u8` | Entero sin signo de 8 bits |
| `string` / `str` | `String` | Coerción automática de literales `"..."`; `&str` con `ref` |
| `bool` | `bool` | Booleano estándar |
| `List[T]` / `Array[T]` / `list[T]` | `Vec<T>` | Vector dinámico |
| `Dictionary[K, V]` / `map[K, V]` | `std::collections::HashMap<K, V>` | Mapa hash estándar |
| `DateTime` | `chrono::DateTime<chrono::Utc>` | Fecha y hora UTC |
| `Guid` / `Uuid` | `uuid::Uuid` | Identificador único UUID v4 |
| `Option[T]` | `Option<T>` | Valores opcionales (`Some(v)` / `None`) |
| `Result[T, E]` | `Result<T, E>` | Manejo explícito de errores (`Ok(v)` / `Err(e)`) |
| `Arc[T]` | `std::sync::Arc<T>` | Conteo atómico de referencias para concurrencia |
| `void` / `()` | `()` | Unidad (retorno implícito si se omite `: Tipo`) |

---

## Casos de Uso y Decisiones

- **¿Por qué `int` → `i64` y `float` → `f64`?** Evita fricciones constantes de conversión entre `i32`, `usize` y `i64` en APIs web con SQL (`sea-orm`) y JSON (`serde`). Tipos específicos (`i32`, `u64`, `Decimal`) seguirán accesibles cuando se necesiten.
- **¿Por qué `{ }` sin indentación significativa?** Elimina errores sutiles de tabuladores/espacios y simplifica la generación de código y el formateo automático, conservando una lectura directa y natural.
