# 22 — Empaquetado `.vsix` y Releases Binarios (`v1.0`)

## Estado de Implementación
- [x] Especificación de empaquetado VS Code y publicación multiplataforma.
- [x] `.vscodeignore` en `editors/vscode/` y workflow `.github/workflows/release.yml` (Fase 23).

---

## Resumen

Al publicar un tag `v*` (por ejemplo `v1.0.0`), `.github/workflows/release.yml` automatiza la distribución oficial de FlowRust:

1. **Binarios nativos (`flowrust` y `flowrust-lsp`):** Compilados en `--release --locked` para Linux (`x86_64-unknown-linux-gnu`), Windows (`x86_64-pc-windows-msvc`) y macOS (`aarch64-apple-darwin`).
2. **Extensión VS Code (`.vsix`):** Empaquetada desde `editors/vscode/` con `@vscode/vsce package` respetando `.vscodeignore`.
3. **GitHub Releases:** Publica automáticamente los archivos `.tar.gz`, `.zip` y `.vsix` junto con las notas de lanzamiento.
