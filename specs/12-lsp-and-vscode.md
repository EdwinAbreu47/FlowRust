# 12 — Language Server (`flowrust-lsp`) y Extensión VS Code

## Estado de Implementación
- [x] Especificación de `flowrust-lsp` y extensión VS Code.
- [x] Crate `crates/flowrust-lsp` con diagnósticos, autocompletado, hover y formateo/reorganización (`textDocument/formatting`) (Fase 13).
- [x] Extensión `editors/vscode/` con gramática TextMate, icono oficial de FlowRust, *Format Document* (`Shift+Alt+F`) y comando `FlowRust: Formatear y Reorganizar Archivo` (Fase 13).

---

## Resumen

Para brindar soporte completo en editores modernos:
1. **`flowrust-lsp` (`crates/flowrust-lsp`):**
   - Servidor **LSP** sobre `stdin`/`stdout` (JSON-RPC 2.0).
   - **Diagnósticos en vivo (`publishDiagnostics`):** Errores de `parse_source` y `typecheck::check_program` al abrir o editar `.fr`.
   - **Autocompletado (`completion`):** Palabras clave, tipos (`int`, `str`, `list[T]`, `AuthUser`, `ValidatedJson[T]`, `Page[T]`), atributos `@...` y símbolos declarados en el archivo.
   - **Hover (`hover`):** Documentación contextual sobre tipos y declaraciones locales.
   - **Formateo y Reorganización (`textDocument/formatting`):** Ordena y deduplica `import "..."` al inicio del archivo y formatea bloques `{ }` con indentación de 4 espacios mediante `formatter::organize_and_format_source`.
2. **Extensión VS Code (`editors/vscode/`):**
   - Incluye el logo oficial (`images/icon.png`), resaltado TextMate (`flowrust.tmLanguage.json`), configuración de llaves/comentarios (`language-configuration.json`) y cliente LSP nativo (`extension.js`) sin requerir `npm install`.

---

## Uso en VS Code

1. Compila el servidor LSP:
   ```powershell
   cargo build --release -p flowrust-lsp
   ```
2. Copia o enlaza `editors/vscode` en tu carpeta de extensiones de VS Code (`~/.vscode/extensions/flowrust`) y configura `flowrust.lsp.path` apuntando a `flowrust-lsp`.
3. Usa `Shift+Alt+F` (*Format Document*) o ejecuta **"FlowRust: Formatear y Reorganizar Archivo"** desde la paleta de comandos (`Ctrl+Shift+P`).
