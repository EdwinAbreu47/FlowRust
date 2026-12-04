# 07 — Módulos Multi-archivo (`import`), `enum`/`match`, Listas y `flowrust fmt`

## Estado de Implementación
- [x] Especificación de `import`, `enum`, `match`, literales de lista `[...]` y `flowrust fmt`.
- [x] Lexer, AST, parser y codegen de `import`, `enum`, `match`, `[...]` e indexación (Fase 8).
- [x] Cargador recursivo `loader.rs` con detección de ciclos y formateador `formatter.rs` + `flowrust fmt` (Fase 8).

---

## Resumen

Para escalar a aplicaciones reales sin concentrar todo en un único archivo, FlowRust incorpora:
1. **`import "ruta.fr"`** para dividir entidades, DTOs, handlers y rutas en múltiples archivos.
2. **`enum` y `match`** con variantes unitarias, tupla o struct y conversión automática de `.` a `::` en patrones (`Priority.High => ...`).
3. **Literales de lista `[1, 2, 3]` e indexación `items[0]`**, compilados a `vec![1, 2, 3]` y `items[0]`.
4. **`flowrust fmt [ruta]`** para formatear archivos `.fr` de forma determinista con indentación de 4 espacios.

---

## Sintaxis y Ejemplo (`.fr`)

```flowrust
import "dtos/task_dto.fr"

enum TaskPriority {
    Low,
    Medium,
    High,
}

fn priority_label(p: TaskPriority): string {
    let labels = ["baja", "media", "alta"]
    match p {
        TaskPriority.Low => return labels[0]
        TaskPriority.Medium => return labels[1]
        TaskPriority.High => {
            return labels[2]
        }
    }
}
```

---

## Reglas Semánticas

1. **Resolución de `import`:**
   - Las rutas se resuelven de forma relativa al archivo que declara el `import`.
   - El cargador (`loader::load_program_from_file`) evita duplicados y detecta ciclos de importación en tiempo de compilación.
2. **`enum` y OpenAPI:**
   - Los `enum` generan `#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]`.
   - Si todas las variantes de un `enum` son unitarias, el generador OpenAPI 3.1 lo exporta automáticamente como `"type": "string", "enum": [...]`.
3. **Formateo (`flowrust fmt`):**
   - Valida primero que el archivo `.fr` sea sintácticamente correcto antes de reescribirlo.
   - Con `--check` retorna código de salida distinto de cero si el archivo requiere formateo (ideal para CI).
