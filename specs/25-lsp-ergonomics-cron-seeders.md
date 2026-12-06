# 25 — LSP Inteligente, Coerción de Listas, Relaciones ORM, `@cron` y Seeders (`v0.1.2` / VS Code `v0.3.2`)

## 1. Mejoras en `flowrust-lsp` y Extensión VS Code (`v0.3.2`)
- **Autocompletado inteligente tras `.` (`dto.` / `Note.`)**:
  - Al escribir `<var>.` (donde `<var>` es un parámetro `Validated[Dto]`, `Dto`, `AppState`, `AuthUser` o una variable local `let`), `flowrust-lsp` sugiere únicamente los campos o métodos de ese tipo.
  - Al escribir `<Entity>.` (por ejemplo `Note.`), sugiere sus métodos ORM (`find`, `get_or_404`, `delete_by_id`, `find_by_id`, `insert`, `update` y `find_with_<rel>`).
- **Signature Help (`textDocument/signatureHelp`)**:
  - Activado con `(` y `,`, muestra la firma completa y resalta el parámetro activo para funciones del proyecto, métodos `impl` y helpers integrados (`issue_token`, `hash_password`, `verify_password`, `ok`, `created`, `get_or_404`, etc.).
- **Inlay Hints (`textDocument/inlayHint`)**:
  - Muestra el tipo inferido `: <Tipo>` junto a declaraciones `let x = ...` sin anotación explícita.
- **Comando `FlowRust: Restart LSP Server` (`flowrust.restartLsp`)**:
  - Reinicia el proceso `flowrust-lsp` desde la paleta de comandos de VS Code sin recargar toda la ventana.

---

## 2. Ergonomía del Lenguaje y Framework (`v0.1.2`)

### Coerción de listas de strings (`["member"]`)
- Al pasar literales de lista como `["member", "editor"]` a `issue_token(...)`, funciones tipadas con `List[string]` (`Vec<String>`) o campos de `struct` con `List[string]`, el compilador emite `vec!["member".to_string(), "editor".to_string()]` automáticamente.
- `flowrust_runtime::security::issue_token` acepta `impl IntoIterator<Item = impl Into<String>>`.

### Helpers de relaciones ORM (`find_with_<rel>` / `<rel>(db)`)
Para entidades con `@belongs_to` o `@has_many`:
```flowrust
entity User {
    @primary_key
    id: long
    @has_many(entity = "Note")
    notes: List[Note]
}

entity Note {
    @primary_key
    id: long
    owner_id: long
    @belongs_to(entity = "User", from = "owner_id", to = "id")
    owner: User
}
```
Se generan automáticamente:
- `Note.find_with_owner(state.db, id).await?` → `(NoteModel, Option[UserModel])`
- `User.find_with_notes(state.db, id).await?` → `(UserModel, List[NoteModel])`
- `note.owner(state.db).await?` → `Option[UserModel]`
- `user.notes(state.db).await?` → `List[NoteModel]`

### Scheduler / Cron nativo (`@cron`)
```flowrust
@cron("*/5 * * * *")
async fn cleanup_expired(state: AppState): void {
    # Se ejecuta automáticamente en segundo plano al arrancar la app
}
```
Respaldado por `flowrust_runtime::cron::spawn_cron_task` y `cron_matches` sobre expresiones cron estándar de 5 campos (`min hora día mes día_semana`).

### Seeders (`@seeder` y `flowrust db seed`)
```flowrust
@seeder
async fn seed_admin(state: AppState): void {
    let hashed = hash_password("secret123")?
    let admin = UserActiveModel {
        email: "admin@flowrust.dev",
        password_hash: hashed,
    }
    let _saved = admin.insert(state.db).await?
}
```
Ejecución desde la CLI:
```bash
flowrust db seed src/main.fr
flowrust db seed src/main.fr --database-url postgres://...
```

### Database-First Scaffolding (`flowrust db pull`)
Genera entidades `.fr` (`@table`, `@primary_key`, `@unique`, `@belongs_to`) conectándose a una base de datos existente (**PostgreSQL**, **MySQL** o **SQLite**):
```bash
flowrust db pull --database-url postgres://user:pass@localhost:5432/erp_db --out src/entities/models.fr
flowrust db pull --tables users,invoices
```
