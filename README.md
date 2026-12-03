<p align="center">
  <img src="docs/assets/logo.png" alt="FlowRust Logo" width="380" />
</p>

# FlowRust

**FlowRust** es un framework y lenguaje orientado a la construcción de **APIs web** con sintaxis limpia y expresiva (bloques `{ }`, sin indentación significativa ni `;` obligatorio), **tipado estático explícito en contratos**, `ref` / `mut` legibles y compilación respaldada por el ecosistema de **Rust** (`tokio`, `axum`, `serde`, `sea-orm`, `jsonwebtoken`, `argon2`).

## Estructura del Repositorio

```text
FlowRust/
├── Cargo.toml                  # Workspace raíz de Cargo
├── specs/                      # Especificaciones oficiales y roadmap (base de docs & landing)
│   ├── 00-roadmap.md
│   ├── 01-syntax-and-types.md
│   ├── 02-seaorm-layer.md
│   ├── 03-http-routing-and-errors.md
│   ├── 04-di-and-mediator.md
│   └── 05-jwt-and-security.md
├── crates/
│   ├── flowrust-runtime/       # Runtime compartido (ApiError, ValidatedJson, Mediator, JWT/Argon2)
│   ├── flowrust-compiler/      # Lexer, Parser, AST y Codegen (.fr -> Rust)
│   └── flowrust-cli/           # CLI `flowrust` (new, check, build)
└── examples/
    └── tasks_api/
        ├── src/main.fr         # API de ejemplo escrita en FlowRust
        └── generated/          # Proyecto Rust equivalente generado y verificable
```

## Verificación Rápida

```powershell
cargo check --workspace
cargo test --workspace
```

Consulta [specs/00-roadmap.md](specs/00-roadmap.md) para ver el progreso por fases.
