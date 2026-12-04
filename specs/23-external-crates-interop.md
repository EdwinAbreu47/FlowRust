# 23 — Interoperabilidad con Crates Externos (`[dependencies]` + `use`)

## Estado de Implementación
- [x] Especificación de `[dependencies]` en `flowrust.toml` y sentencia `use` en `.fr`.
- [x] `TokenKind::Use`, `Item::Use(String)`, parser y codegen deduplicado en `flowrust-compiler` (Fase 24).
- [x] Lectura e inyección de `[dependencies]` en `Cargo.toml` generado desde `flowrust-cli` (Fase 24).

---

## Resumen

Para utilizar cualquier librería del ecosistema Rust (`crates.io`, rutas locales o git) directamente en FlowRust:

1. **Declaración en `flowrust.toml`:**
   ```toml
   [dependencies]
   reqwest = { version = "0.12", features = ["json"] }
   chrono = { version = "0.4", features = ["serde"] }
   ```
2. **Importación en `.fr` con `use`:**
   - Acepta tanto sintaxis con punto (`use reqwest.Client`, `use chrono.{DateTime, Utc}`) como con `::` (`use reqwest::Client`).
   - El compilador emite `use ...;` deduplicados en la cabecera del Rust generado.
