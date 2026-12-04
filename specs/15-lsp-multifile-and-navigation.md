# 15 — LSP Multi-archivo, Go-to-Definition y Rename

## Estado de Implementación
- [x] Especificación de resolución multi-archivo y navegación en IDE.
- [x] Cargador `load_project_with_overrides` con trazabilidad por archivo en `flowrust-compiler` (`loader.rs`) (Fase 16).
- [x] Diagnósticos, autocompletado, hover, `textDocument/definition` y `textDocument/rename` multi-archivo en `flowrust-lsp` y `editors/vscode/` (Fase 16).

---

## Resumen

Para proyectos modulares (*Vertical Slice* o arquitectura por capas) divididos con `import "..."`, `flowrust-lsp` resuelve el grafo completo del proyecto desde `flowrust.toml` (`entry = "src/main.fr"`), manteniendo en memoria los buffers sin guardar del editor:

1. **Diagnósticos y Completado Multi-archivo:** `compute_diagnostics_for_uri`, `compute_completions_with_state` y `compute_hover_with_state` ven entidades, DTOs, enums, interfaces, funciones y validadores declarados en otros archivos `.fr`.
2. **Go-to-Definition (`F12` / `textDocument/definition`):** Navega directamente al archivo y línea exacta donde se declaró el símbolo.
3. **Rename Symbol (`F2` / `textDocument/rename`):** Renombra identificadores de forma consistente en todos los archivos `.fr` del proyecto.
