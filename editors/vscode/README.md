# FlowRust Language Support for Visual Studio Code

Soporte oficial de IDE para **FlowRust (`.fr`)**, el lenguaje web expresivo compilado a Rust nativo (`Axum`, `SeaORM`, `Tokio`, `Mediator`, `FluentValidation`, `JWT`, `Scalar`).

## Características Principales

- **FlowRust Explorer (Sidebar):** vista lateral con **Endpoints** agrupados por recurso (`Auth`, `Notes`, etc.), **Entidades**, **Validators** y **Tests** con navegación directa al código.
- **Inteligencia Semántica vía `flowrust-lsp`:**
  - Diagnósticos en vivo multi-archivo (`import`s y typecheck previo a `rustc`).
  - **Outline & Breadcrumbs**, **Go-to-Definition (`F12`)**, **Find All References (`Shift+F12`)** y **Rename (`F2`)**.
  - Autocompletado contextual para campos de DTO dentro de `rule_for(...)`, métodos de `RuleBuilder` y columnas `<Entity>Column.`.
  - **Quick Fixes (`Ctrl+.`)** para generar `validator` o añadir `auth: AuthUser`.
  - Formateo y organización de `import`s (`Shift+Alt+F`).
- **Snippets Productivos:** `entity`, `dto`, `validator`, `route-post`, `route-get`, `cmd`, `test`.
- **CLI Integrado:** botones en la barra de estado para **`FlowRust Dev`** (`flowrust dev` con recarga en vivo) y **`Scalar /docs`**, además de asistente para crear nuevos *Vertical Slices*.

## Requisitos

Instala el CLI y el Language Server con Cargo:

```powershell
cargo install flowrust-cli flowrust-lsp
```

*(O configura `flowrust.lsp.path` en tus ajustes de VS Code si usas un binario personalizado.)*
