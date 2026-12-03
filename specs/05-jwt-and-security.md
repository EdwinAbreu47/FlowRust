# 05 — Seguridad, JWT, Argon2 y Middlewares

## Estado de Implementación
- [x] Especificación de `Claims`, `AuthUser`, `@require_role`, `argon2`, CORS y middlewares.
- [x] Implementación de `JwtConfig`, `Claims`, `AuthUser`, `require_role`, `require_any_role`, `hash_password`, `verify_password`, `AppConfig`, `RateLimiter` y `build_cors_layer` en `flowrust-runtime` (Fase 0 / Fase 5).
- [x] Codegen de `@require_role(...)` y cableado automático de `AppConfig`, CORS, `RequestId` y `RateLimiter` en `flowrust-compiler` (Fase 5).

---

## Resumen

La seguridad en FlowRust es de primera clase y se apoya en crates auditados de Rust:
- **`jsonwebtoken`** para emisión y verificación de tokens JWT con `Claims` tipados.
- **`argon2`** para hashing seguro de contraseñas.
- **Extractor `AuthUser`** en `axum` que responde automáticamente `401 Unauthorized` con `ApiError`.
- **Guards de rol (`@require_role(...)`)** que responden `403 Forbidden` con `ApiError`.
- **Middlewares sobre `tower-http` / `axum`** para CORS, `RequestId` y *Rate Limiting*.

---

## Sintaxis y Ejemplo (`.fr`)

```flowrust
@post("/api/v1/tasks")
@require_role("member")
async fn create_task(
    auth: AuthUser,
    State(ref state): State[AppState],
    ValidatedJson(dto): ValidatedJson[CreateTaskDto]
) -> Result[(StatusCode, Json[TaskResponseDto]), ApiError] {
    let cmd = CreateTaskCmd {
        title: dto.title,
        owner_id: auth.user_id()?,
    }
    let created = state.mediator.send(cmd).await?
    return Ok((StatusCode::CREATED, Json(created)))
}
```

---

## Reglas Semánticas

1. **Extractor `AuthUser`:**
   - Lee el encabezado `Authorization: Bearer <token>`.
   - Valida firma, expiración (`exp`) e issuer/audience si están configurados.
   - Si falta el header, el formato es inválido o el token expiró/es inválido, retorna `ApiError::Unauthorized` (`401`).
2. **Autorización por roles (`@require_role("admin")` o `require_role(&auth, "admin")`):**
   - Verifica que `auth.claims.roles` contenga el rol exigido.
   - Si no lo tiene, retorna `ApiError::Forbidden` (`403`).
3. **Hashing de contraseñas:**
   - Siempre usa `Argon2id` (`argon2::Argon2::default()`) con salt aleatorio CSPRNG (`OsRng`). Nunca almacena contraseñas en texto plano ni usa SHA-256 directo.
4. **Secretos y entorno:**
   - Los secretos JWT (`JWT_SECRET`) y cadenas de conexión (`DATABASE_URL`) se leen de variables de entorno al arranque mediante un helper tipado, fallando rápido (`fail-fast`) si faltan en producción.
5. **Middlewares `axum`:**
   - `RequestId`: asigna `x-request-id` UUID v4 a cada petición/respuesta.
   - `CORS`: configurable por orígenes permitidos explícitos (sin `*` con credenciales).
   - `RateLimit`: capa configurable por IP/ruta sobre `tower`.

---

## Mapeo a Rust

```rust
// Extractor AuthUser implementa FromRequestParts<S> donde S: AsRef<JwtConfig>
pub async fn create_task(
    auth: AuthUser,
    State(state): State<AppState>,
    ValidatedJson(dto): ValidatedJson<CreateTaskDto>,
) -> Result<(StatusCode, Json<TaskResponseDto>), ApiError> {
    require_role(&auth, "member")?;
    // ...
}
```

---

## Casos de Uso y Decisiones

- **¿Por qué `S: AsRef<JwtConfig>` en `FromRequestParts`?** Permite que cualquier aplicación use su propio `AppState` sin acoplar `AuthUser` a una estructura de estado fija; basta con que `AppState` implemente `AsRef<JwtConfig>`.
