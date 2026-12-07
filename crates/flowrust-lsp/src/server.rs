use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
};

use flowrust_compiler::{
    CompileError,
    ast::Item,
    formatter,
    loader::{self, LoadedProject},
    parse_source,
    typecheck,
};
use serde_json::{Value, json};

#[derive(Default)]
pub struct LspState {
    pub root_dir: Option<PathBuf>,
    pub documents: HashMap<String, String>,
}

/// Convierte un URI `file://...` a `PathBuf` (soportando rutas Windows y codificación `%3A`).
pub fn uri_to_path(uri: &str) -> Option<PathBuf> {
    let raw = uri.strip_prefix("file://")?;
    let decoded = percent_decode(raw);
    let cleaned = if cfg!(windows) && decoded.starts_with('/') && decoded.as_bytes().get(2) == Some(&b':') {
        &decoded[1..]
    } else {
        decoded.as_str()
    };
    let p = PathBuf::from(cleaned);
    Some(fs::canonicalize(&p).unwrap_or(p))
}

/// Convierte una ruta local a URI `file:///...`.
pub fn path_to_uri(path: &Path) -> String {
    let abs = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let s = abs.to_string_lossy().replace('\\', "/");
    let s = s.strip_prefix("//?/").unwrap_or(&s);
    if s.starts_with('/') {
        format!("file://{s}")
    } else {
        format!("file:///{s}")
    }
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3])
                && let Ok(val) = u8::from_str_radix(hex, 16)
            {
                out.push(val);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Resuelve el entrypoint `.fr` del proyecto buscando `flowrust.toml` o `src/main.fr`.
pub fn resolve_project_entry(uri: &str, root_dir: Option<&Path>) -> Option<PathBuf> {
    let file_path = uri_to_path(uri)?;
    let mut dir = file_path.parent();
    while let Some(d) = dir {
        let toml_path = d.join("flowrust.toml");
        if toml_path.exists() {
            let entry_rel = fs::read_to_string(&toml_path)
                .ok()
                .and_then(|txt| {
                    txt.lines().find_map(|l| {
                        let t = l.trim();
                        t.strip_prefix("entry")
                            .and_then(|rest| rest.trim().strip_prefix('='))
                            .map(|v| v.trim().trim_matches('"').to_string())
                    })
                })
                .unwrap_or_else(|| "src/main.fr".to_string());
            let candidate = d.join(entry_rel);
            if candidate.exists() {
                return Some(fs::canonicalize(&candidate).unwrap_or(candidate));
            }
        }
        dir = d.parent();
    }

    if let Some(root) = root_dir {
        let main_fr = root.join("src").join("main.fr");
        if main_fr.exists() {
            return Some(fs::canonicalize(&main_fr).unwrap_or(main_fr));
        }
    }

    Some(file_path)
}

fn load_workspace_project(state: &LspState, uri: &str) -> Option<LoadedProject> {
    let entry = resolve_project_entry(uri, state.root_dir.as_deref())?;
    let mut overrides = HashMap::new();
    for (doc_uri, text) in &state.documents {
        if let Some(p) = uri_to_path(doc_uri) {
            overrides.insert(p, text.clone());
        }
    }
    loader::load_project_with_overrides(&entry, &overrides).ok()
}

/// Calcula diagnósticos LSP (sintaxis + typecheck) para un documento `.fr` aislado.
pub fn compute_diagnostics(text: &str) -> Vec<Value> {
    match parse_source(text) {
        Ok(program) => match typecheck::check_program(&program) {
            Ok(()) => Vec::new(),
            Err(diags) => diags
                .into_iter()
                .map(|d| make_diagnostic(d.line, d.col, &d.message))
                .collect(),
        },
        Err(err) => {
            let (line, col, msg) = match err {
                CompileError::LexError { message, line, col } => (line, col, message),
                CompileError::ParseError { message, line, col } => (line, col, message),
                other => (1, 1, other.to_string()),
            };
            vec![make_diagnostic(line, col, &msg)]
        }
    }
}

/// Calcula diagnósticos multi-archivo resolviendo `import`s del proyecto cuando es posible.
pub fn compute_diagnostics_for_uri(state: &LspState, uri: &str, text: &str) -> Vec<Value> {
    if let Err(err) = parse_source(text) {
        let (line, col, msg) = match err {
            CompileError::LexError { message, line, col } => (line, col, message),
            CompileError::ParseError { message, line, col } => (line, col, message),
            other => (1, 1, other.to_string()),
        };
        return vec![make_diagnostic(line, col, &msg)];
    }

    let Some(project) = load_workspace_project(state, uri) else {
        return compute_diagnostics(text);
    };

    let current_path = uri_to_path(uri);
    let mut local_lines: HashSet<(usize, usize)> = HashSet::new();
    if let Some(cp) = &current_path {
        for li in &project.items {
            if &li.file == cp {
                local_lines.insert((li.item.span.line, li.item.span.col));
            }
        }
    }

    match typecheck::check_program(&project.program) {
        Ok(()) => Vec::new(),
        Err(diags) => diags
            .into_iter()
            .filter(|d| current_path.is_none() || local_lines.contains(&(d.line, d.col)) || project.files.len() == 1)
            .map(|d| make_diagnostic(d.line, d.col, &d.message))
            .collect(),
    }
}

fn make_diagnostic(line: usize, col: usize, message: &str) -> Value {
    let l = line.saturating_sub(1);
    let c = col.saturating_sub(1);
    json!({
        "range": {
            "start": { "line": l, "character": c },
            "end": { "line": l, "character": c + 1 }
        },
        "severity": 1,
        "source": "flowrust",
        "message": message
    })
}

/// Genera sugerencias de autocompletado (palabras clave, tipos, atributos y símbolos locales).
pub fn compute_completions(text: &str) -> Vec<Value> {
    let mut items = Vec::new();

    for (kw, detail) in [
        ("entity", "Declaración de entidad SeaORM"),
        ("struct", "Estructura de datos / DTO"),
        ("enum", "Enumeración con variantes"),
        ("interface", "Contrato / trait asíncrono"),
        ("impl", "Implementación de métodos o traits"),
        ("mod", "Módulo o grupo de rutas"),
        ("import", "Importar otro archivo .fr"),
        ("use", "Importar símbolo o crate externo de Rust"),
        ("validator", "Bloque FluentValidation para un DTO"),
        ("rule_for", "Regla fluida para un campo dentro de validator"),
        ("when", "Condición de ejecución para reglas de validación"),
        ("unless", "Condición inversa para reglas de validación"),
        ("string", "Tipo de texto (`String`)"),
        ("long", "Entero de 64 bits (`i64`)"),
        ("List", "Lista dinámica (`Vec<T>`)"),
        ("ApiResult", "Respuesta JSON tipada `Result<Json<ApiResponse<T>>, ApiError>` (`{ success, message, data }`)"),
        ("ApiCreated", "Respuesta `201 Created` tipada `Result<(StatusCode, Json<ApiResponse<T>>), ApiError>`"),
        ("RawApiResult", "Respuesta JSON directa sin envoltorio `Result<Json<T>, ApiError>`"),
        ("RawApiCreated", "Respuesta `201 Created` directa sin envoltorio"),
        ("Validated", "Extractor JSON con validación automática (`ValidatedJson<T>`)"),
        ("test", "Bloque de prueba unitaria"),
        ("async fn", "Función asíncrona"),
        ("fn", "Función síncrona"),
        ("match", "Coincidencia de patrones"),
        ("ref", "Préstamo inmutable"),
        ("mut", "Referencia o variable mutable"),
    ] {
        items.push(json!({ "label": kw, "kind": 14, "detail": detail }));
    }

    for (ty, detail) in [
        ("int", "Entero de 64 bits (i64)"),
        ("long", "Entero de 64 bits (alias estándar de int / i64)"),
        ("float", "Flotante de 64 bits (f64)"),
        ("double", "Flotante de 64 bits (alias estándar de float / f64)"),
        ("decimal", "Flotante de 64 bits (alias estándar de float / f64)"),
        ("str", "Cadena UTF-8 (String)"),
        ("string", "Cadena UTF-8 (alias estándar de str / String)"),
        ("byte", "Entero sin signo de 8 bits (u8)"),
        ("void", "Tipo unidad ()"),
        ("bool", "Booleano (true/false)"),
        ("DateTime", "Fecha y hora UTC (chrono::DateTime<Utc>)"),
        ("Guid", "Identificador único UUID v4 (uuid::Uuid)"),
        ("list[T]", "Lista dinámica (Vec<T>)"),
        ("List[T]", "Lista dinámica (alias estándar de list[T] / Vec<T>)"),
        ("map[K, V]", "Mapa hash (HashMap<K, V>)"),
        ("Dictionary[K, V]", "Mapa hash (alias estándar de map[K, V] / HashMap<K, V>)"),
        ("Option[T]", "Valor opcional"),
        ("Result[T, E]", "Resultado con error explícito"),
        ("ApiResult[T]", "Alias de Result[Json[ApiResponse[T]], ApiError]"),
        ("ApiCreated[T]", "Alias de Result[(StatusCode, Json[ApiResponse[T]]), ApiError]"),
        ("RawApiResult[T]", "Alias de Result[Json[T], ApiError] sin envoltorio"),
        ("Validated[T]", "Extractor JSON con validate() (422)"),
        ("DatabaseJobStore", "Cola persistente de trabajos en _flowrust_jobs"),
        ("RealtimeHub", "Hub pub/sub en memoria o Redis Pub/Sub"),
        ("RealtimeMessage", "Mensaje tipado para salas en tiempo real"),
        ("Arc[T]", "Referencia atómica compartida"),
        ("AuthUser", "Extractor JWT autenticado (401)"),
        ("ValidatedJson[T]", "Extractor JSON con validate() (422)"),
        ("Page[T]", "Respuesta paginada"),
        ("ApiError", "Error HTTP JSON unificado"),
    ] {
        items.push(json!({ "label": ty, "kind": 25, "detail": detail }));
    }

    for (attr, detail) in [
        ("@table(\"\")", "Nombre de tabla SQL en SeaORM"),
        ("@primary_key", "Clave primaria de entidad"),
        ("@unique", "Restricción única en columna"),
        ("@has_many(entity = \"\")", "Relación uno-a-muchos"),
        ("@belongs_to(entity = \"\", from = \"\", to = \"\")", "Relación muchos-a-uno"),
        ("@min_len(3)", "Longitud mínima en DTO"),
        ("@max_len(120)", "Longitud máxima en DTO"),
        ("@not_empty", "Campo obligatorio no vacío"),
        ("@email", "Validación de formato email"),
        ("@range(0, 100)", "Rango numérico permitido"),
        ("@group(\"/api/v1\")", "Prefijo de rutas Axum"),
        ("@get(\"/\")", "Endpoint HTTP GET"),
        ("@post(\"/\")", "Endpoint HTTP POST"),
        ("@patch(\"/{id}\")", "Endpoint HTTP PATCH"),
        ("@delete(\"/{id}\")", "Endpoint HTTP DELETE"),
        ("@require_role(\"member\")", "Guard de autorización por rol (403)"),
        ("@cron(\"*/5 * * * *\")", "Tarea programada periódica en el arranque"),
        ("@seeder", "Función de población de datos (flowrust db seed)"),
    ] {
        items.push(json!({ "label": attr, "kind": 15, "detail": detail }));
    }

    append_program_completions(&mut items, parse_source(text).ok().as_ref());
    items
}

/// Completado multi-archivo resolviendo símbolos importados en todo el proyecto.
pub fn compute_completions_with_state(state: &LspState, uri: &str, text: &str) -> Vec<Value> {
    let mut items = compute_completions(text);
    let mut seen: HashSet<String> = items
        .iter()
        .filter_map(|v| v.get("label").and_then(Value::as_str).map(String::from))
        .collect();

    if let Some(project) = load_workspace_project(state, uri) {
        let mut extra = Vec::new();
        append_program_completions(&mut extra, Some(&project.program));
        for item in extra {
            if let Some(lbl) = item.get("label").and_then(Value::as_str)
                && seen.insert(lbl.to_string())
            {
                items.push(item);
            }
        }
    }
    items
}

fn append_program_completions(items: &mut Vec<Value>, program: Option<&flowrust_compiler::ast::Program>) {
    let Some(program) = program else {
        return;
    };
    for item in &program.items {
        match &item.node {
            Item::Entity(e) => items.push(json!({ "label": e.name, "kind": 7, "detail": "Entity" })),
            Item::Struct(s) => items.push(json!({ "label": s.name, "kind": 22, "detail": "Struct / DTO" })),
            Item::Enum(e) => items.push(json!({ "label": e.name, "kind": 13, "detail": "Enum" })),
            Item::Interface(i) => items.push(json!({ "label": i.name, "kind": 8, "detail": "Interface" })),
            Item::Function(f) => items.push(json!({ "label": f.sig.name, "kind": 3, "detail": "Function" })),
            Item::Validator(v) => items.push(json!({ "label": v.name, "kind": 7, "detail": format!("Validator for {}", v.target) })),
            _ => {}
        }
    }
}

/// Calcula información `hover` para el token bajo `(line, character)` (base 0).
pub fn compute_hover(text: &str, line: usize, character: usize) -> Option<Value> {
    let line_str = text.lines().nth(line)?;
    let word = extract_word_at(line_str, character)?;

    if let Some(d) = builtin_hover_doc(&word) {
        return Some(json!({ "contents": { "kind": "markdown", "value": d } }));
    }

    if let Ok(program) = parse_source(text)
        && let Some(v) = hover_in_program(&program, &word)
    {
        return Some(v);
    }

    None
}

/// Calcula `hover` con soporte multi-archivo usando el proyecto cargado.
pub fn compute_hover_with_state(
    state: &LspState,
    uri: &str,
    text: &str,
    line: usize,
    character: usize,
) -> Option<Value> {
    if let Some(local) = compute_hover(text, line, character) {
        return Some(local);
    }
    let line_str = text.lines().nth(line)?;
    let word = extract_word_at(line_str, character)?;
    let project = load_workspace_project(state, uri)?;
    hover_in_program(&project.program, &word)
}

fn builtin_hover_doc(word: &str) -> Option<&'static str> {
    match word {
        "int" => Some("`int` / `long` → `i64` (entero de 64 bits)"),
        "long" => Some("`long` → `i64` (entero de 64 bits)"),
        "float" => Some("`float` / `double` → `f64` (flotante de 64 bits)"),
        "str" | "string" => Some("`str` / `string` → `String` (`&str` cuando se pasa con `ref`)"),
        "bool" => Some("`bool` → booleano estándar"),
        "AuthUser" => Some("Extractor JWT de FlowRust. Responde `401 Unauthorized` con `ApiError` si falta el token o es inválido."),
        "ValidatedJson" | "Validated" => Some("Extractor JSON de Axum que ejecuta `T::validate()`. Responde `422` si falla la validación."),
        "validator" => Some("Bloque FluentValidation (`validator MiValidator for MiDto { rule_for(campo)... }`)."),
        "rule_for" => Some("Inicia una cadena de reglas FluentValidation sobre un campo del DTO."),
        "ApiError" => Some("Error HTTP unificado de FlowRust serializado como `{ success: false, codigo, message, mensaje, detalles }`."),
        "ApiResult" => Some("Alias de `Result[Json[ApiResponse[T]], ApiError]` para respuestas JSON `200 OK` con `{ success, message, data }` (útil con `ok(data)` o `ok_msg(data, msg)`)."),
        "ApiCreated" => Some("Alias de `Result[(StatusCode, Json[ApiResponse[T]]), ApiError]` para respuestas `201 Created` con `{ success, message, data }` (útil con `created(data)` o `created_msg(data, msg)`)."),
        "RawApiResult" => Some("Alias de `Result[Json[T], ApiError]` sin envoltorio (útil con `raw_ok(data)`)."),
        "DatabaseJobStore" => Some("Cola persistente de trabajos en segundo plano sobre SeaORM (`_flowrust_jobs`)."),
        "RealtimeHub" => Some("Hub pub/sub para salas en tiempo real en memoria o vía `RedisRealtimeBackend`."),
        "Mediator" => Some("Despachador modular de `Command` y `Query` (`Mediator.new()`)."),
        "Page" => Some("Respuesta paginada `Page[T]` (`items`, `total`, `page`, `per_page`, `total_pages`)."),
        _ => None,
    }
}

fn hover_in_program(program: &flowrust_compiler::ast::Program, word: &str) -> Option<Value> {
    for item in &program.items {
        match &item.node {
            Item::Entity(e) if e.name == word => {
                return Some(json!({
                    "contents": { "kind": "markdown", "value": format!("**entity `{}`** ({} campos)", e.name, e.fields.len()) }
                }));
            }
            Item::Struct(s) if s.name == word => {
                return Some(json!({
                    "contents": { "kind": "markdown", "value": format!("**struct `{}`** ({} campos)", s.name, s.fields.len()) }
                }));
            }
            Item::Enum(e) if e.name == word => {
                return Some(json!({
                    "contents": { "kind": "markdown", "value": format!("**enum `{}`** ({} variantes)", e.name, e.variants.len()) }
                }));
            }
            Item::Interface(i) if i.name == word => {
                return Some(json!({
                    "contents": { "kind": "markdown", "value": format!("**interface `{}`** ({} métodos)", i.name, i.methods.len()) }
                }));
            }
            Item::Function(f) if f.sig.name == word => {
                return Some(json!({
                    "contents": { "kind": "markdown", "value": format!("**fn `{}`** ({} parámetros)", f.sig.name, f.sig.params.len()) }
                }));
            }
            Item::Validator(v) if v.name == word => {
                return Some(json!({
                    "contents": { "kind": "markdown", "value": format!("**validator `{}`** for `{}`", v.name, v.target) }
                }));
            }
            _ => {}
        }
    }
    None
}

/// Resuelve `textDocument/definition` entre múltiples archivos del proyecto.
pub fn compute_definition(
    state: &LspState,
    uri: &str,
    text: &str,
    line: usize,
    character: usize,
) -> Option<Value> {
    let line_str = text.lines().nth(line)?;
    let word = extract_word_at(line_str, character)?;

    if let Some(project) = load_workspace_project(state, uri) {
        for li in &project.items {
            if let Some((sym_name, sym_line, sym_col)) = item_declaration_location(&li.item)
                && sym_name == word
            {
                let target_uri = path_to_uri(&li.file);
                let l = sym_line.saturating_sub(1);
                let c = sym_col.saturating_sub(1);
                return Some(json!({
                    "uri": target_uri,
                    "range": {
                        "start": { "line": l, "character": c },
                        "end": { "line": l, "character": c + sym_name.len() }
                    }
                }));
            }
        }
    }

    if let Ok(program) = parse_source(text) {
        for item in &program.items {
            if let Some((sym_name, sym_line, sym_col)) = item_declaration_location(item)
                && sym_name == word
            {
                let l = sym_line.saturating_sub(1);
                let c = sym_col.saturating_sub(1);
                return Some(json!({
                    "uri": uri,
                    "range": {
                        "start": { "line": l, "character": c },
                        "end": { "line": l, "character": c + sym_name.len() }
                    }
                }));
            }
        }
    }

    None
}

fn item_declaration_location(item: &flowrust_compiler::span::Spanned<Item>) -> Option<(&str, usize, usize)> {
    let name = match &item.node {
        Item::Entity(e) => e.name.as_str(),
        Item::Struct(s) => s.name.as_str(),
        Item::Enum(e) => e.name.as_str(),
        Item::Interface(i) => i.name.as_str(),
        Item::Function(f) => f.sig.name.as_str(),
        Item::Validator(v) => v.name.as_str(),
        Item::Mod(m) => m.name.as_str(),
        _ => return None,
    };
    Some((name, item.span.line, item.span.col))
}

/// Renombra un símbolo (`textDocument/rename`) en todos los archivos `.fr` del proyecto.
pub fn compute_rename(
    state: &LspState,
    uri: &str,
    text: &str,
    line: usize,
    character: usize,
    new_name: &str,
) -> Option<Value> {
    if new_name.trim().is_empty() {
        return None;
    }
    let line_str = text.lines().nth(line)?;
    let word = extract_word_at(line_str, character)?;
    if word.starts_with('@') {
        return None;
    }

    let file_sources = collect_workspace_sources(state, uri, text);

    let mut changes = serde_json::Map::new();
    for (file_uri, src) in file_sources {
        let mut edits = Vec::new();
        for (line_idx, line_txt) in src.lines().enumerate() {
            for col in find_word_occurrences(line_txt, &word) {
                edits.push(json!({
                    "range": {
                        "start": { "line": line_idx, "character": col },
                        "end": { "line": line_idx, "character": col + word.len() }
                    },
                    "newText": new_name
                }));
            }
        }
        if !edits.is_empty() {
            changes.insert(file_uri, Value::Array(edits));
        }
    }

    if changes.is_empty() {
        None
    } else {
        Some(json!({ "changes": Value::Object(changes) }))
    }
}

fn find_word_occurrences(line: &str, word: &str) -> Vec<usize> {
    let mut cols = Vec::new();
    let mut start = 0;
    while let Some(pos) = line[start..].find(word) {
        let abs = start + pos;
        let before_ok = abs == 0
            || !is_ident_char(line[..abs].chars().next_back().unwrap_or(' '));
        let after_idx = abs + word.len();
        let after_ok = after_idx >= line.len()
            || !is_ident_char(line[after_idx..].chars().next().unwrap_or(' '));
        if before_ok && after_ok {
            cols.push(line[..abs].chars().count());
        }
        start = abs + word.len();
    }
    cols
}

fn is_ident_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// Formatea y reorganiza el documento completo devolviendo un `TextEdit[]` LSP.
pub fn compute_formatting_edits(text: &str) -> Vec<Value> {
    let Ok(formatted) = formatter::organize_and_format_source(text) else {
        return Vec::new();
    };
    if formatted == text.replace("\r\n", "\n") {
        return Vec::new();
    }
    let line_count = text.lines().count();
    let last_line_len = text.lines().last().map(|l| l.len()).unwrap_or(0);
    vec![json!({
        "range": {
            "start": { "line": 0, "character": 0 },
            "end": { "line": line_count, "character": last_line_len }
        },
        "newText": formatted
    })]
}

fn extract_word_at(line: &str, col: usize) -> Option<String> {
    let chars: Vec<char> = line.chars().collect();
    if chars.is_empty() {
        return None;
    }
    let idx = col.min(chars.len().saturating_sub(1));
    if !is_word_char(chars[idx]) {
        return None;
    }
    let mut start = idx;
    while start > 0 && is_word_char(chars[start - 1]) {
        start -= 1;
    }
    let mut end = idx + 1;
    while end < chars.len() && is_word_char(chars[end]) {
        end += 1;
    }
    Some(chars[start..end].iter().collect())
}

fn is_word_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_' || c == '@'
}

fn collect_workspace_sources(state: &LspState, uri: &str, text: &str) -> Vec<(String, String)> {
    let mut file_sources = Vec::new();
    if let Some(project) = load_workspace_project(state, uri) {
        for file_path in &project.files {
            let file_uri = path_to_uri(file_path);
            let content = state
                .documents
                .get(&file_uri)
                .cloned()
                .or_else(|| fs::read_to_string(file_path).ok());
            if let Some(src) = content {
                file_sources.push((file_uri, src));
            }
        }
    } else {
        file_sources.push((uri.to_string(), text.to_string()));
    }
    file_sources
}

/// Autocompletado contextual considerando la posición del cursor (`rule_for(...)`, `Column.`, `RuleBuilder`).
pub fn compute_completions_at(
    state: &LspState,
    uri: &str,
    text: &str,
    line: usize,
    character: usize,
) -> Vec<Value> {
    if let Some(line_str) = text.lines().nth(line) {
        let prefix: String = line_str.chars().take(character).collect();
        let trimmed = prefix.trim_end();

        // 1. Dentro de `rule_for(` en un bloque `validator X for TargetDto`
        if trimmed.ends_with("rule_for(")
            && let Some(target_dto) = find_enclosing_validator_target(text, line)
            && let Some(fields) = find_struct_fields_in_workspace(state, uri, text, &target_dto)
        {
            return fields
                .into_iter()
                .map(|f| {
                    json!({
                        "label": f,
                        "kind": 5,
                        "detail": format!("Campo de {target_dto}")
                    })
                })
                .collect();
        }

        // 2. Cadena fluida tras `rule_for(...).` o continuación de regla
        if is_in_validator_chain(text, line, trimmed) {
            return fluent_rule_completions();
        }

        // 3. Columnas de entidad tras `<Entity>Column.`
        if let Some(entity_name) = extract_column_prefix(trimmed)
            && let Some(fields) = find_struct_fields_in_workspace(state, uri, text, &entity_name)
        {
            return fields
                .into_iter()
                .map(|f| {
                    let col = to_pascal_case(&f);
                    json!({
                        "label": col,
                        "kind": 20,
                        "detail": format!("Columna de {entity_name}")
                    })
                })
                .collect();
        }

        // 4. Autocompletado inteligente tras `<Ident>.` (Entity ORM methods o Struct/DTO fields)
        if let Some(dot_ident) = extract_dot_ident(trimmed) {
            if let Some(entity_methods) = entity_orm_completions(state, uri, text, &dot_ident) {
                return entity_methods;
            }
            if let Some(var_type) = resolve_var_type_at(text, line, &dot_ident)
                && let Some(field_items) = struct_field_completions(state, uri, text, &var_type)
            {
                return field_items;
            }
        }
    }

    compute_completions_with_state(state, uri, text)
}

fn find_enclosing_validator_target(text: &str, cursor_line: usize) -> Option<String> {
    let lines: Vec<&str> = text.lines().collect();
    for idx in (0..=cursor_line.min(lines.len().saturating_sub(1))).rev() {
        let l = lines[idx].trim();
        if l.starts_with("validator ") && l.contains(" for ") {
            let after_for = l.split(" for ").nth(1)?;
            let target = after_for.split(|c: char| !is_ident_char(c)).next()?.trim();
            if !target.is_empty() {
                return Some(target.to_string());
            }
        }
        if l == "}" && idx < cursor_line {
            // heurística simple: si encontramos cierre a nivel raíz antes de otro validator
        }
    }
    None
}

fn is_in_validator_chain(text: &str, cursor_line: usize, trimmed_prefix: &str) -> bool {
    if !trimmed_prefix.ends_with('.') {
        return false;
    }
    if trimmed_prefix.contains("rule_for(") {
        return true;
    }
    let lines: Vec<&str> = text.lines().collect();
    let prev = cursor_line.checked_sub(1).and_then(|i| lines.get(i)).map(|s| s.trim()).unwrap_or("");
    (prev.starts_with("rule_for(") || prev.starts_with('.'))
        && find_enclosing_validator_target(text, cursor_line).is_some()
}

fn fluent_rule_completions() -> Vec<Value> {
    [
        ("not_empty()", "El campo o colección no puede estar vacío"),
        ("not_blank()", "No puede contener solo espacios en blanco"),
        ("min_len(3)", "Longitud mínima de caracteres"),
        ("max_len(120)", "Longitud máxima de caracteres"),
        ("length_between(3, 120)", "Longitud entre mínimo y máximo"),
        ("email()", "Formato de correo electrónico válido"),
        ("starts_with(\"\")", "Debe iniciar con el prefijo dado"),
        ("ends_with(\"\")", "Debe terminar con el sufijo dado"),
        ("contains(\"\")", "Debe contener la subcadena"),
        ("alphanumeric()", "Solo caracteres alfanuméricos"),
        ("digits_only()", "Solo dígitos numéricos"),
        ("greater_than(0)", "Valor numérico mayor que"),
        ("less_than(100)", "Valor numérico menor que"),
        ("inclusive_between(1, 100)", "Rango numérico inclusivo"),
        ("min_items(1)", "Mínimo de elementos en lista"),
        ("must(|v| true, \"Mensaje\")", "Predicado personalizado"),
        ("when(cond)", "Aplica regla solo si se cumple condición"),
        ("unless(cond)", "Aplica regla solo si no se cumple condición"),
        ("with_message(\"Mensaje\")", "Mensaje de error personalizado"),
        ("with_code(\"CODE\")", "Código de error personalizado"),
    ]
    .into_iter()
    .map(|(label, detail)| json!({ "label": label, "kind": 2, "detail": detail }))
    .collect()
}

fn extract_column_prefix(trimmed: &str) -> Option<String> {
    let without_dot = trimmed.strip_suffix('.')?;
    let ident: String = without_dot
        .chars()
        .rev()
        .take_while(|c| is_ident_char(*c))
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    ident.strip_suffix("Column").map(str::to_string)
}

fn find_struct_fields_in_workspace(
    state: &LspState,
    uri: &str,
    text: &str,
    type_name: &str,
) -> Option<Vec<String>> {
    let mut programs = Vec::new();
    if let Ok(p) = parse_source(text) {
        programs.push(p);
    }
    if let Some(project) = load_workspace_project(state, uri) {
        programs.push(project.program);
    }
    for prog in programs {
        for item in prog.items {
            match item.node {
                Item::Struct(s) if s.name == type_name => {
                    return Some(s.fields.into_iter().map(|f| f.node.name).collect());
                }
                Item::Entity(e) if e.name == type_name => {
                    return Some(e.fields.into_iter().map(|f| f.node.name).collect());
                }
                _ => {}
            }
        }
    }
    scan_fields_fallback(text, type_name)
}

fn scan_fields_fallback(text: &str, type_name: &str) -> Option<Vec<String>> {
    let mut in_target = false;
    let mut fields = Vec::new();
    for raw in text.lines() {
        let l = raw.trim();
        if !in_target {
            if l.starts_with(&format!("struct {type_name} "))
                || l.starts_with(&format!("struct {type_name}{{"))
                || l.starts_with(&format!("entity {type_name} "))
                || l.starts_with(&format!("entity {type_name}{{"))
            {
                in_target = true;
            }
            continue;
        }
        if l.starts_with('}') {
            break;
        }
        if l.starts_with('@') || l.starts_with('#') || l.starts_with("//") || l.is_empty() {
            continue;
        }
        if let Some((name, _)) = l.split_once(':') {
            let field = name.trim();
            if !field.is_empty() && field.chars().all(is_ident_char) {
                fields.push(field.to_string());
            }
        }
    }
    if fields.is_empty() { None } else { Some(fields) }
}

fn to_pascal_case(s: &str) -> String {
    s.split('_')
        .filter(|p| !p.is_empty())
        .map(|p| {
            let mut chars = p.chars();
            match chars.next() {
                Some(first) => format!("{}{}", first.to_uppercase(), chars.as_str()),
                None => String::new(),
            }
        })
        .collect()
}

/// Genera símbolos jerárquicos (`textDocument/documentSymbol`) para Outline y breadcrumbs.
pub fn compute_document_symbols(text: &str) -> Vec<Value> {
    let Ok(program) = parse_source(text) else {
        return Vec::new();
    };
    let mut symbols = Vec::new();
    for item in &program.items {
        let l0 = item.span.line.saturating_sub(1);
        let c0 = item.span.col.saturating_sub(1);
        let range = json!({
            "start": { "line": l0, "character": c0 },
            "end": { "line": l0, "character": c0 + 1 }
        });
        match &item.node {
            Item::Entity(e) => {
                let children: Vec<Value> = e
                    .fields
                    .iter()
                    .map(|f| {
                        let fl = f.span.line.saturating_sub(1);
                        let fc = f.span.col.saturating_sub(1);
                        let r = json!({
                            "start": { "line": fl, "character": fc },
                            "end": { "line": fl, "character": fc + f.node.name.len() }
                        });
                        json!({
                            "name": f.node.name,
                            "kind": 8,
                            "range": r,
                            "selectionRange": r
                        })
                    })
                    .collect();
                symbols.push(json!({
                    "name": e.name,
                    "detail": "entity",
                    "kind": 5,
                    "range": range,
                    "selectionRange": range,
                    "children": children
                }));
            }
            Item::Struct(s) => {
                let children: Vec<Value> = s
                    .fields
                    .iter()
                    .map(|f| {
                        let fl = f.span.line.saturating_sub(1);
                        let fc = f.span.col.saturating_sub(1);
                        let r = json!({
                            "start": { "line": fl, "character": fc },
                            "end": { "line": fl, "character": fc + f.node.name.len() }
                        });
                        json!({
                            "name": f.node.name,
                            "kind": 8,
                            "range": r,
                            "selectionRange": r
                        })
                    })
                    .collect();
                symbols.push(json!({
                    "name": s.name,
                    "detail": "struct",
                    "kind": 23,
                    "range": range,
                    "selectionRange": range,
                    "children": children
                }));
            }
            Item::Validator(v) => {
                symbols.push(json!({
                    "name": v.name,
                    "detail": format!("validator for {}", v.target),
                    "kind": 5,
                    "range": range,
                    "selectionRange": range
                }));
            }
            Item::Enum(e) => {
                symbols.push(json!({
                    "name": e.name,
                    "detail": "enum",
                    "kind": 10,
                    "range": range,
                    "selectionRange": range
                }));
            }
            Item::Interface(i) => {
                symbols.push(json!({
                    "name": i.name,
                    "detail": "interface",
                    "kind": 11,
                    "range": range,
                    "selectionRange": range
                }));
            }
            Item::Mod(m) => {
                let children: Vec<Value> = m
                    .items
                    .iter()
                    .filter_map(|sub| {
                        if let Item::Function(f) = &sub.node {
                            let fl = sub.span.line.saturating_sub(1);
                            let fc = sub.span.col.saturating_sub(1);
                            let r = json!({
                                "start": { "line": fl, "character": fc },
                                "end": { "line": fl, "character": fc + f.sig.name.len() }
                            });
                            Some(json!({
                                "name": f.sig.name,
                                "kind": 12,
                                "range": r,
                                "selectionRange": r
                            }))
                        } else {
                            None
                        }
                    })
                    .collect();
                symbols.push(json!({
                    "name": m.name,
                    "detail": "mod",
                    "kind": 2,
                    "range": range,
                    "selectionRange": range,
                    "children": children
                }));
            }
            Item::Function(f) => {
                symbols.push(json!({
                    "name": f.sig.name,
                    "detail": "fn",
                    "kind": 12,
                    "range": range,
                    "selectionRange": range
                }));
            }
            Item::Test(t) => {
                symbols.push(json!({
                    "name": format!("test \"{}\"", t.name),
                    "detail": "test",
                    "kind": 12,
                    "range": range,
                    "selectionRange": range
                }));
            }
            _ => {}
        }
    }
    symbols
}

/// Encuentra todas las referencias (`textDocument/references`) de un símbolo en el proyecto.
pub fn compute_references(
    state: &LspState,
    uri: &str,
    text: &str,
    line: usize,
    character: usize,
) -> Vec<Value> {
    let Some(line_str) = text.lines().nth(line) else {
        return Vec::new();
    };
    let Some(word) = extract_word_at(line_str, character) else {
        return Vec::new();
    };
    if word.starts_with('@') {
        return Vec::new();
    }

    let mut locations = Vec::new();
    for (file_uri, src) in collect_workspace_sources(state, uri, text) {
        for (line_idx, line_txt) in src.lines().enumerate() {
            for col in find_word_occurrences(line_txt, &word) {
                locations.push(json!({
                    "uri": file_uri,
                    "range": {
                        "start": { "line": line_idx, "character": col },
                        "end": { "line": line_idx, "character": col + word.len() }
                    }
                }));
            }
        }
    }
    locations
}

/// Genera Quick Fixes (`textDocument/codeAction`) para DTOs sin validator y rutas con `@require_role`.
pub fn compute_code_actions(uri: &str, text: &str, range_start_line: usize) -> Vec<Value> {
    let Ok(program) = parse_source(text) else {
        return Vec::new();
    };
    let mut actions = Vec::new();

    let existing_validators: HashSet<String> = program
        .items
        .iter()
        .filter_map(|it| match &it.node {
            Item::Validator(v) => Some(v.target.clone()),
            _ => None,
        })
        .collect();

    for item in &program.items {
        if let Item::Struct(s) = &item.node
            && s.name.ends_with("Dto")
            && !existing_validators.contains(&s.name)
            && !s.fields.is_empty()
        {
            let validator_name = format!("{}Validator", s.name.trim_end_matches("Dto"));
            let mut snippet = format!("\nvalidator {validator_name} for {} {{\n", s.name);
            for f in &s.fields {
                snippet.push_str(&format!("    rule_for({}).not_empty()\n", f.node.name));
            }
            snippet.push_str("}\n");

            let insert_line = text.lines().count();
            actions.push(json!({
                "title": format!("FlowRust: Generar {validator_name} para {}", s.name),
                "kind": "quickfix",
                "edit": {
                    "changes": {
                        uri: [{
                            "range": {
                                "start": { "line": insert_line, "character": 0 },
                                "end": { "line": insert_line, "character": 0 }
                            },
                            "newText": snippet
                        }]
                    }
                }
            }));
        }

        if let Item::Mod(m) = &item.node {
            for sub in &m.items {
                if let Item::Function(f) = &sub.node
                    && sub.span.line.saturating_sub(1).abs_diff(range_start_line) <= 5
                {
                    let has_role = f.sig.attrs.iter().any(|a| a.node.name == "require_role");
                    let has_auth = f.sig.params.iter().any(|p| match &p.node {
                        flowrust_compiler::ast::Param::Typed { ty, .. } => matches!(
                            &ty.node,
                            flowrust_compiler::ast::TypeExpr::Named { path, .. } if path.last().map(String::as_str) == Some("AuthUser")
                        ),
                        _ => false,
                    });
                    if has_role && !has_auth {
                        let fn_line = sub.span.line.saturating_sub(1);
                        if let Some(line_txt) = text.lines().nth(fn_line)
                            && let Some(paren_idx) = line_txt.find('(')
                        {
                            let insert_text = if f.sig.params.is_empty() {
                                "auth: AuthUser".to_string()
                            } else {
                                "auth: AuthUser, ".to_string()
                            };
                            actions.push(json!({
                                "title": "FlowRust: Agregar parámetro auth: AuthUser",
                                "kind": "quickfix",
                                "edit": {
                                    "changes": {
                                        uri: [{
                                            "range": {
                                                "start": { "line": fn_line, "character": paren_idx + 1 },
                                                "end": { "line": fn_line, "character": paren_idx + 1 }
                                            },
                                            "newText": insert_text
                                        }]
                                    }
                                }
                            }));
                        }
                    }
                }
            }
        }
    }

    actions
}

/// Resumen estructural del proyecto para el Sidebar Explorer de VS Code.
pub fn compute_project_overview(state: &LspState, uri: &str, text: &str) -> Value {
    let mut endpoints = Vec::new();
    let mut entities = Vec::new();
    let mut validators = Vec::new();
    let mut tests = Vec::new();

    for (file_uri, src) in collect_workspace_sources(state, uri, text) {
        let Ok(prog) = parse_source(&src) else {
            continue;
        };
        for item in &prog.items {
            match &item.node {
                Item::Entity(e) => {
                    let table = e
                        .attrs
                        .iter()
                        .find(|a| a.node.name == "table")
                        .and_then(|a| match a.node.args.first() {
                            Some(flowrust_compiler::ast::AttrArg::Positional(sp)) => {
                                match &sp.node {
                                    flowrust_compiler::ast::Expr::Str(s) => Some(s.clone()),
                                    _ => None,
                                }
                            }
                            _ => None,
                        })
                        .unwrap_or_else(|| e.name.to_lowercase());
                    entities.push(json!({
                        "name": e.name,
                        "table": table,
                        "fields": e.fields.len(),
                        "uri": file_uri,
                        "line": item.span.line.saturating_sub(1)
                    }));
                }
                Item::Validator(v) => {
                    validators.push(json!({
                        "name": v.name,
                        "target": v.target,
                        "rules": v.rules.len(),
                        "uri": file_uri,
                        "line": item.span.line.saturating_sub(1)
                    }));
                }
                Item::Test(t) => {
                    tests.push(json!({
                        "name": t.name,
                        "uri": file_uri,
                        "line": item.span.line.saturating_sub(1)
                    }));
                }
                Item::Mod(m) => {
                    let group_prefix = m
                        .attrs
                        .iter()
                        .find(|a| a.node.name == "group")
                        .and_then(|a| match a.node.args.first() {
                            Some(flowrust_compiler::ast::AttrArg::Positional(sp)) => {
                                match &sp.node {
                                    flowrust_compiler::ast::Expr::Str(s) => Some(s.clone()),
                                    _ => None,
                                }
                            }
                            _ => None,
                        });
                    if let Some(prefix) = group_prefix {
                        let resource = derive_resource_tag(&prefix, &m.name);
                        for sub in &m.items {
                            if let Item::Function(f) = &sub.node {
                                for method in ["get", "post", "patch", "delete"] {
                                    if let Some(sub_path) = f
                                        .sig
                                        .attrs
                                        .iter()
                                        .find(|a| a.node.name == method)
                                        .and_then(|a| match a.node.args.first() {
                                            Some(flowrust_compiler::ast::AttrArg::Positional(sp)) => {
                                                match &sp.node {
                                                    flowrust_compiler::ast::Expr::Str(s) => Some(s.clone()),
                                                    _ => None,
                                                }
                                            }
                                            _ => None,
                                        })
                                    {
                                        let p = prefix.trim_end_matches('/');
                                        let full = if sub_path == "/" || sub_path.is_empty() {
                                            p.to_string()
                                        } else if sub_path.starts_with('/') {
                                            format!("{p}{sub_path}")
                                        } else {
                                            format!("{p}/{sub_path}")
                                        };
                                        endpoints.push(json!({
                                            "group": resource,
                                            "method": method.to_uppercase(),
                                            "path": full,
                                            "name": f.sig.name,
                                            "uri": file_uri,
                                            "line": sub.span.line.saturating_sub(1)
                                        }));
                                    }
                                }
                            }
                        }
                    }
                }
                _ => {}
            }
        }
    }

    json!({
        "endpoints": endpoints,
        "entities": entities,
        "validators": validators,
        "tests": tests
    })
}

fn derive_resource_tag(prefix: &str, mod_name: &str) -> String {
    let seg = prefix
        .split('/')
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.starts_with('{'))
        .filter(|s| {
            let l = s.to_ascii_lowercase();
            l != "api" && !(l.starts_with('v') && l.len() >= 2 && l[1..].chars().all(|c| c.is_ascii_digit()))
        })
        .next_back();
    match seg {
        Some(s) => to_pascal_case(&s.replace('-', "_")),
        None => mod_name.to_string(),
    }
}

fn extract_dot_ident(trimmed: &str) -> Option<String> {
    let without_dot = trimmed.strip_suffix('.')?;
    let ident: String = without_dot
        .chars()
        .rev()
        .take_while(|c| is_ident_char(*c))
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    if ident.is_empty() { None } else { Some(ident) }
}

fn collect_workspace_programs(state: &LspState, uri: &str, text: &str) -> Vec<flowrust_compiler::ast::Program> {
    let mut programs = Vec::new();
    if let Ok(p) = parse_source(text) {
        programs.push(p);
    }
    if let Some(project) = load_workspace_project(state, uri) {
        programs.push(project.program);
    }
    programs
}

fn entity_orm_completions(
    state: &LspState,
    uri: &str,
    text: &str,
    entity_name: &str,
) -> Option<Vec<Value>> {
    let default_orm_items = |extra: Vec<Value>| {
        let mut out = vec![
            json!({ "label": "find", "kind": 2, "detail": format!("{entity_name}::find() — SeaORM Select") }),
            json!({ "label": "get_or_404", "kind": 2, "detail": format!("{entity_name}.get_or_404(db, id) -> Result[{entity_name}, ApiError]") }),
            json!({ "label": "delete_by_id", "kind": 2, "detail": format!("{entity_name}::delete_by_id(id)") }),
            json!({ "label": "find_by_id", "kind": 2, "detail": format!("{entity_name}::find_by_id(id)") }),
            json!({ "label": "insert", "kind": 2, "detail": format!("Insertar {entity_name}ActiveModel") }),
            json!({ "label": "update", "kind": 2, "detail": format!("Actualizar {entity_name}ActiveModel") }),
        ];
        out.extend(extra);
        out
    };

    let programs = collect_workspace_programs(state, uri, text);
    for prog in programs {
        for item in prog.items {
            if let Item::Entity(e) = item.node
                && e.name == entity_name
            {
                let mut extra = Vec::new();
                for f in &e.fields {
                    for attr in &f.node.attrs {
                        if attr.node.name == "belongs_to" || attr.node.name == "has_many" {
                            let helper = format!("find_with_{}", f.node.name);
                            extra.push(json!({
                                "label": helper,
                                "kind": 2,
                                "detail": format!("{entity_name}.{helper}(db, id) — Relación {}", attr.node.name)
                            }));
                        }
                    }
                }
                return Some(default_orm_items(extra));
            }
        }
    }

    // Fallback cuando el buffer actual tiene errores de sintaxis (ej. línea incompleta con `.`)
    let has_entity_decl = text.lines().any(|raw| {
        let l = raw.trim();
        l.starts_with(&format!("entity {entity_name} "))
            || l.starts_with(&format!("entity {entity_name}{{"))
    });
    if has_entity_decl {
        return Some(default_orm_items(Vec::new()));
    }
    None
}

fn unwrap_wrapper_type(ty: &str) -> String {
    let t = ty.trim();
    for prefix in ["Validated[", "ValidatedJson[", "Option[", "Arc[", "ref ", "mut "] {
        if let Some(rest) = t.strip_prefix(prefix) {
            let inner = rest.strip_suffix(']').unwrap_or(rest).trim();
            return unwrap_wrapper_type(inner);
        }
    }
    if let Some((head, _)) = t.split_once('<') {
        return head.trim().to_string();
    }
    t.split(|c: char| !is_ident_char(c))
        .next()
        .unwrap_or(t)
        .to_string()
}

fn resolve_var_type_at(text: &str, cursor_line: usize, var_name: &str) -> Option<String> {
    let lines: Vec<&str> = text.lines().collect();
    let max_idx = cursor_line.min(lines.len().saturating_sub(1));

    // Buscar hacia atrás parámetros de función y `let var = ...`
    for idx in (0..=max_idx).rev() {
        let l = lines[idx].trim();
        // Parámetro: `dto: Validated[RegisterDto]` o `dto: RegisterDto`
        let pattern = format!("{var_name}:");
        if let Some(pos) = l.find(&pattern) {
            let before_ok = pos == 0 || !is_ident_char(l.as_bytes()[pos - 1] as char);
            if before_ok {
                let after = l[pos + pattern.len()..].trim();
                let raw_ty = after
                    .split([',', ')', '=', '{'])
                    .next()
                    .unwrap_or("")
                    .trim();
                if !raw_ty.is_empty() {
                    return Some(unwrap_wrapper_type(raw_ty));
                }
            }
        }

        // Declaración `let [mut] var = ...`
        let let_pat = format!("let {var_name} ");
        let let_mut_pat = format!("let mut {var_name} ");
        let let_eq = format!("let {var_name}=");
        if l.starts_with(&let_pat) || l.starts_with(&let_mut_pat) || l.starts_with(&let_eq) {
            if let Some((_, rhs)) = l.split_once('=')
                && let Some(inferred) = infer_expr_type(rhs.trim(), None, Some(text))
            {
                return Some(unwrap_wrapper_type(&inferred));
            }
        }
    }
    None
}

fn format_type_expr(ty: &flowrust_compiler::ast::TypeExpr) -> String {
    use flowrust_compiler::ast::TypeExpr;
    match ty {
        TypeExpr::Unit => "void".to_string(),
        TypeExpr::Tuple(items) => {
            let parts: Vec<String> = items.iter().map(|t| format_type_expr(&t.node)).collect();
            format!("({})", parts.join(", "))
        }
        TypeExpr::Named { path, generics } => {
            let base = path.join("::");
            if generics.is_empty() {
                base
            } else {
                let args: Vec<String> = generics.iter().map(|g| format_type_expr(&g.node)).collect();
                format!("{base}[{}]", args.join(", "))
            }
        }
    }
}

fn struct_field_completions(
    state: &LspState,
    uri: &str,
    text: &str,
    type_name: &str,
) -> Option<Vec<Value>> {
    if type_name == "AppState" {
        return Some(
            [
                ("db", "DatabaseConnection"),
                ("jwt", "JwtConfig"),
                ("mailer", "Mailer"),
                ("jobs", "DatabaseJobStore"),
                ("realtime", "RealtimeHub"),
            ]
            .into_iter()
            .map(|(n, ty)| json!({ "label": n, "kind": 5, "detail": format!("{n}: {ty} (AppState)") }))
            .collect(),
        );
    }
    if type_name == "AuthUser" {
        return Some(
            [
                ("user_id", "str (JWT subject)", 5),
                ("email", "Option[str]", 5),
                ("roles", "list[str]", 5),
                ("has_role", "fn(&self, role: str) -> bool", 2),
                ("is_admin", "fn(&self) -> bool", 2),
            ]
            .into_iter()
            .map(|(n, ty, kind)| json!({ "label": n, "kind": kind, "detail": format!("{ty} (AuthUser)") }))
            .collect(),
        );
    }

    let programs = collect_workspace_programs(state, uri, text);
    for prog in programs {
        for item in prog.items {
            match item.node {
                Item::Struct(s) if s.name == type_name => {
                    return Some(
                        s.fields
                            .into_iter()
                            .map(|f| {
                                let ty = format_type_expr(&f.node.ty.node);
                                json!({
                                    "label": f.node.name,
                                    "kind": 5,
                                    "detail": format!("{}: {ty} ({type_name})", f.node.name)
                                })
                            })
                            .collect(),
                    );
                }
                Item::Entity(e) if e.name == type_name => {
                    let mut out: Vec<Value> = e
                        .fields
                        .iter()
                        .map(|f| {
                            let ty = format_type_expr(&f.node.ty.node);
                            json!({
                                "label": f.node.name,
                                "kind": 5,
                                "detail": format!("{}: {ty} ({type_name})", f.node.name)
                            })
                        })
                        .collect();
                    for f in &e.fields {
                        for attr in &f.node.attrs {
                            if attr.node.name == "has_many" || attr.node.name == "belongs_to" {
                                out.push(json!({
                                    "label": f.node.name,
                                    "kind": 2,
                                    "detail": format!("async fn {}(db) — Relación {}", f.node.name, attr.node.name)
                                }));
                            }
                        }
                    }
                    return Some(out);
                }
                _ => {}
            }
        }
    }

    scan_fields_fallback(text, type_name).map(|fields| {
        fields
            .into_iter()
            .map(|f| json!({ "label": f, "kind": 5, "detail": format!("Campo de {type_name}") }))
            .collect()
    })
}

/// Calcula `textDocument/signatureHelp` para la llamada activa bajo el cursor.
pub fn compute_signature_help(
    state: &LspState,
    uri: &str,
    text: &str,
    line: usize,
    character: usize,
) -> Option<Value> {
    let line_str = text.lines().nth(line)?;
    let prefix: String = line_str.chars().take(character).collect();
    let chars: Vec<char> = prefix.chars().collect();

    let mut depth = 0i32;
    let mut active_param = 0usize;
    let mut open_paren_idx = None;
    let mut in_str = false;

    for idx in (0..chars.len()).rev() {
        let c = chars[idx];
        if c == '"' && (idx == 0 || chars[idx - 1] != '\\') {
            in_str = !in_str;
            continue;
        }
        if in_str {
            continue;
        }
        match c {
            ')' => depth += 1,
            '(' => {
                if depth == 0 {
                    open_paren_idx = Some(idx);
                    break;
                }
                depth -= 1;
            }
            ',' if depth == 0 => active_param += 1,
            _ => {}
        }
    }

    let paren_idx = open_paren_idx?;
    let before_paren: String = chars[..paren_idx].iter().collect();
    let trimmed = before_paren.trim_end();
    let fn_name: String = trimmed
        .chars()
        .rev()
        .take_while(|c| is_ident_char(*c) || *c == '.')
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    if fn_name.is_empty() {
        return None;
    }

    let sig = lookup_signature(state, uri, text, &fn_name)?;
    let params_json: Vec<Value> = sig
        .params
        .iter()
        .map(|p| json!({ "label": p }))
        .collect();

    Some(json!({
        "signatures": [{
            "label": sig.label,
            "parameters": params_json
        }],
        "activeSignature": 0,
        "activeParameter": active_param.min(sig.params.len().saturating_sub(1))
    }))
}

struct SigInfo {
    label: String,
    params: Vec<String>,
}

fn lookup_signature(state: &LspState, uri: &str, text: &str, fn_name: &str) -> Option<SigInfo> {
    let bare = fn_name.rsplit('.').next().unwrap_or(fn_name);
    if let Some((label, params)) = builtin_signature(bare) {
        return Some(SigInfo {
            label: label.to_string(),
            params: params.into_iter().map(str::to_string).collect(),
        });
    }

    let programs = collect_workspace_programs(state, uri, text);
    for prog in programs {
        if let Some(sig) = find_fn_sig_in_items(&prog.items, bare) {
            return Some(sig);
        }
    }
    scan_fn_sig_fallback(text, bare)
}

fn scan_fn_sig_fallback(text: &str, target: &str) -> Option<SigInfo> {
    for raw in text.lines() {
        let l = raw.trim();
        let after_fn = l
            .strip_prefix("async fn ")
            .or_else(|| l.strip_prefix("fn "));
        let Some(rest) = after_fn else {
            continue;
        };
        let Some((name, after_name)) = rest.split_once('(') else {
            continue;
        };
        if name.trim() != target {
            continue;
        }
        let Some((params_str, after_paren)) = after_name.split_once(')') else {
            continue;
        };
        let params: Vec<String> = params_str
            .split(',')
            .map(str::trim)
            .filter(|p| !p.is_empty())
            .map(str::to_string)
            .collect();
        let ret_part = after_paren.trim().trim_end_matches('{').trim();
        let ret = if let Some(r) = ret_part.strip_prefix("->") {
            format!(" -> {}", r.trim())
        } else if let Some(r) = ret_part.strip_prefix(':') {
            format!(" -> {}", r.trim())
        } else {
            String::new()
        };
        let async_kw = if l.starts_with("async ") { "async " } else { "" };
        let label = format!("{async_kw}fn {target}({}){ret}", params.join(", "));
        return Some(SigInfo { label, params });
    }
    None
}

fn sig_info_from_fn(f: &flowrust_compiler::ast::FnDecl) -> SigInfo {
    use flowrust_compiler::ast::{Param, ParamPattern};
    let mut params = Vec::new();
    for p in &f.sig.params {
        match &p.node {
            Param::SelfParam { by_ref, mutable } => {
                let s = match (*by_ref, *mutable) {
                    (true, true) => "&mut self",
                    (true, false) => "&self",
                    _ => "self",
                };
                params.push(s.to_string());
            }
            Param::Typed { pattern, ty } => {
                let pname = match pattern {
                    ParamPattern::Ident { name, .. } => name.clone(),
                    _ => "_".to_string(),
                };
                params.push(format!("{pname}: {}", format_type_expr(&ty.node)));
            }
        }
    }
    let ret = f
        .sig
        .return_type
        .as_ref()
        .map(|r| format!(" -> {}", format_type_expr(&r.node)))
        .unwrap_or_default();
    let async_kw = if f.sig.is_async { "async " } else { "" };
    let label = format!("{async_kw}fn {}({}){ret}", f.sig.name, params.join(", "));
    SigInfo { label, params }
}

fn find_fn_sig_in_items(items: &[flowrust_compiler::span::Spanned<Item>], target: &str) -> Option<SigInfo> {
    for item in items {
        match &item.node {
            Item::Function(f) if f.sig.name == target => {
                return Some(sig_info_from_fn(f));
            }
            Item::Mod(m) => {
                if let Some(found) = find_fn_sig_in_items(&m.items, target) {
                    return Some(found);
                }
            }
            Item::Impl(imp) => {
                for m in &imp.items {
                    if let flowrust_compiler::ast::ImplItem::Function(f) = &m.node
                        && f.sig.name == target
                    {
                        return Some(sig_info_from_fn(f));
                    }
                }
            }
            _ => {}
        }
    }
    None
}

fn builtin_signature(name: &str) -> Option<(&'static str, Vec<&'static str>)> {
    match name {
        "issue_token" => Some((
            "fn issue_token(jwt: &JwtConfig, sub: str, roles: list[str]) -> Result[str, ApiError]",
            vec!["jwt: &JwtConfig", "sub: str", "roles: list[str]"],
        )),
        "hash_password" => Some((
            "fn hash_password(password: &str) -> Result[str, ApiError]",
            vec!["password: &str"],
        )),
        "verify_password" => Some((
            "fn verify_password(password: &str, hash: &str) -> Result[bool, ApiError]",
            vec!["password: &str", "hash: &str"],
        )),
        "ok" => Some(("fn ok(data: T) -> ApiResult[T]", vec!["data: T"])),
        "ok_msg" => Some(("fn ok_msg(data: T, message: str) -> ApiResult[T]", vec!["data: T", "message: str"])),
        "created" => Some(("fn created(data: T) -> ApiCreated[T]", vec!["data: T"])),
        "created_msg" => Some(("fn created_msg(data: T, message: str) -> ApiCreated[T]", vec!["data: T", "message: str"])),
        "raw_ok" => Some(("fn raw_ok(data: T) -> RawApiResult[T]", vec!["data: T"])),
        "raw_created" => Some(("fn raw_created(data: T) -> RawApiCreated[T]", vec!["data: T"])),
        "not_found" => Some(("fn not_found(msg: &str) -> ApiError", vec!["msg: &str"])),
        "bad_request" => Some(("fn bad_request(msg: &str) -> ApiError", vec!["msg: &str"])),
        "unauthorized" => Some(("fn unauthorized(msg: &str) -> ApiError", vec!["msg: &str"])),
        "forbidden" => Some(("fn forbidden(msg: &str) -> ApiError", vec!["msg: &str"])),
        "get_or_404" => Some((
            "async fn get_or_404(db: &DatabaseConnection, id: int) -> Result[Entity, ApiError]",
            vec!["db: &DatabaseConnection", "id: int"],
        )),
        "send_email" => Some((
            "async fn send_email(mailer: &Mailer, to: str, subject: str, body: str) -> Result[void, ApiError]",
            vec!["mailer: &Mailer", "to: str", "subject: str", "body: str"],
        )),
        _ => None,
    }
}

/// Calcula `textDocument/inlayHint` para variables `let x = ...` sin anotación explícita.
pub fn compute_inlay_hints(state: &LspState, uri: &str, text: &str) -> Vec<Value> {
    let programs = collect_workspace_programs(state, uri, text);
    let mut hints = Vec::new();

    for (line_idx, raw) in text.lines().enumerate() {
        let trimmed = raw.trim_start();
        let rest = if let Some(r) = trimmed.strip_prefix("let mut ") {
            r
        } else if let Some(r) = trimmed.strip_prefix("let ") {
            r
        } else {
            continue;
        };

        let Some((lhs, rhs)) = rest.split_once('=') else {
            continue;
        };
        // Si ya tiene anotación explícita `: Tipo`, no emitimos inlay hint
        if lhs.contains(':') {
            continue;
        }
        let var_name = lhs.trim();
        if var_name.is_empty() || !var_name.chars().all(is_ident_char) {
            continue;
        }

        let Some(ty) = infer_expr_type(rhs.trim(), Some(&programs), Some(text)) else {
            continue;
        };

        let Some(var_offset) = raw.find(var_name) else {
            continue;
        };
        let char_pos = raw[..var_offset + var_name.len()].chars().count();

        hints.push(json!({
            "position": { "line": line_idx, "character": char_pos },
            "label": format!(": {ty}"),
            "kind": 1,
            "paddingLeft": false,
            "paddingRight": true
        }));
    }

    hints
}

fn infer_expr_type(
    rhs: &str,
    programs: Option<&[flowrust_compiler::ast::Program]>,
    raw_text: Option<&str>,
) -> Option<String> {
    let expr = rhs.trim().trim_end_matches(';').trim();
    if expr.starts_with('"') {
        return Some("string".to_string());
    }
    if expr == "true" || expr == "false" {
        return Some("bool".to_string());
    }
    if expr.chars().all(|c| c.is_ascii_digit() || c == '_') && !expr.is_empty() {
        return Some("long".to_string());
    }
    if expr.contains('.') && expr.chars().all(|c| c.is_ascii_digit() || c == '.' || c == '_') {
        return Some("double".to_string());
    }
    if expr.starts_with('[') {
        if expr.contains('"') {
            return Some("List[string]".to_string());
        }
        return Some("List".to_string());
    }
    if let Some((head, _)) = expr.split_once('{') {
        let candidate = head.trim();
        if !candidate.is_empty() && candidate.chars().all(is_ident_char) {
            return Some(candidate.to_string());
        }
    }
    if let Some((entity, rest)) = expr.split_once(".get_or_404(")
        && !rest.is_empty()
    {
        return Some(entity.trim().to_string());
    }
    if let Some((entity, _)) = expr.split_once(".find(") {
        return Some(format!("Select[{}]", entity.trim()));
    }
    if expr.starts_with("hash_password(") || expr.starts_with("issue_token(") {
        return Some("string".to_string());
    }
    if expr.starts_with("verify_password(") {
        return Some("bool".to_string());
    }
    if let Some((callee, _)) = expr.split_once('(') {
        let bare = callee.trim().rsplit('.').next().unwrap_or(callee.trim());
        if let Some(progs) = programs {
            for prog in progs {
                if let Some(sig) = find_fn_sig_in_items(&prog.items, bare)
                    && let Some((_, ret)) = sig.label.split_once(" -> ")
                {
                    return Some(ret.trim().to_string());
                }
            }
        }
        if let Some(txt) = raw_text
            && let Some(sig) = scan_fn_sig_fallback(txt, bare)
            && let Some((_, ret)) = sig.label.split_once(" -> ")
        {
            return Some(ret.trim().to_string());
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lsp_computes_diagnostics_completions_hover_and_formatting() {
        let valid_src = "struct TaskDto {\n    id: int\n}\n";
        assert!(compute_diagnostics(valid_src).is_empty());

        let bad_src = "struct TaskDto {\n    id int\n}\n";
        let diags = compute_diagnostics(bad_src);
        assert_eq!(diags.len(), 1);
        assert_eq!(diags[0]["range"]["start"]["line"], 1);

        let completions = compute_completions(valid_src);
        assert!(completions.iter().any(|c| c["label"] == "TaskDto"));
        assert!(completions.iter().any(|c| c["label"] == "@min_len(3)"));

        let hover = compute_hover(valid_src, 0, 8).unwrap();
        assert!(hover["contents"]["value"].as_str().unwrap().contains("TaskDto"));

        let messy = "import \"b.fr\"\nimport \"a.fr\"\nstruct A{\nid:int\n}";
        let edits = compute_formatting_edits(messy);
        assert_eq!(edits.len(), 1);
        assert!(edits[0]["newText"].as_str().unwrap().starts_with("import \"a.fr\""));
    }

    #[test]
    fn lsp_supports_multifile_definition_rename_and_completions() {
        let dir = std::env::temp_dir().join("flowrust_lsp_multifile_test");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("src")).unwrap();

        fs::write(
            dir.join("flowrust.toml"),
            "[project]\nname = \"lsp_test\"\nentry = \"src/main.fr\"\n",
        )
        .unwrap();
        let dto_src = "struct NoteDto {\n    title: str\n}\n";
        let main_src = "import \"dto.fr\"\nfn make_title(n: NoteDto) -> str {\n    return n.title\n}\n";
        fs::write(dir.join("src/dto.fr"), dto_src).unwrap();
        fs::write(dir.join("src/main.fr"), main_src).unwrap();

        let main_uri = path_to_uri(&dir.join("src/main.fr"));
        let dto_uri = path_to_uri(&dir.join("src/dto.fr"));
        let mut state = LspState {
            root_dir: Some(dir.clone()),
            documents: HashMap::new(),
        };
        state.documents.insert(main_uri.clone(), main_src.to_string());

        let completions = compute_completions_with_state(&state, &main_uri, main_src);
        assert!(completions.iter().any(|c| c["label"] == "NoteDto"));

        let def = compute_definition(&state, &main_uri, main_src, 1, 18).unwrap();
        assert_eq!(def["uri"], dto_uri);

        let rename = compute_rename(&state, &main_uri, main_src, 1, 18, "NoteItemDto").unwrap();
        assert!(rename["changes"][&main_uri].is_array());
        assert!(rename["changes"][&dto_uri].is_array());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn lsp_supports_symbols_references_contextual_completion_code_actions_and_overview() {
        let src = r#"@table("notes")
entity Note {
    @primary_key
    id: long
    title: string
}

struct CreateNoteDto {
    title: string
    archived: bool
}

validator CreateNoteValidator for CreateNoteDto {
    rule_for(
}

@group("/api/v1/notes")
mod create_note_route {
    @post("/")
    @require_role("member")
    async fn create_note(state: AppState): ApiCreated[Note] {
        let q = NoteColumn.
        return created(state)
    }
}
"#;
        let state = LspState::default();
        let uri = "file:///demo/main.fr";

        // 1. Autocompletado contextual dentro de `rule_for(` -> campos de CreateNoteDto
        let rule_comps = compute_completions_at(&state, uri, src, 13, 13);
        assert!(rule_comps.iter().any(|c| c["label"] == "title"));
        assert!(rule_comps.iter().any(|c| c["label"] == "archived"));

        // 2. Autocompletado de columnas tras `NoteColumn.`
        let col_comps = compute_completions_at(&state, uri, src, 21, 27);
        assert!(col_comps.iter().any(|c| c["label"] == "Title"));

        // 3. Document symbols & overview sobre fuente válida
        let valid_src = src.replace("rule_for(\n", "rule_for(title).not_empty()\n").replace("NoteColumn.\n", "NoteColumn.Title\n");
        let symbols = compute_document_symbols(&valid_src);
        assert!(symbols.iter().any(|s| s["name"] == "Note"));
        assert!(symbols.iter().any(|s| s["name"] == "CreateNoteValidator"));

        let refs = compute_references(&state, uri, &valid_src, 7, 7);
        assert!(refs.len() >= 2);

        let actions = compute_code_actions(uri, &valid_src, 20);
        assert!(actions.iter().any(|a| a["title"].as_str().unwrap().contains("auth: AuthUser")));

        let overview = compute_project_overview(&state, uri, &valid_src);
        assert_eq!(overview["endpoints"][0]["group"], "Notes");
        assert_eq!(overview["entities"][0]["name"], "Note");
        assert_eq!(overview["validators"][0]["name"], "CreateNoteValidator");
    }

    #[test]
    fn lsp_supports_dot_completion_signature_help_and_inlay_hints() {
        let src = r#"@table("notes")
entity Note {
    @primary_key
    id: long
    title: string
}

struct CreateNoteDto {
    title: string
    archived: bool
}

fn helper_fn(count: long, label: string) -> bool {
    return true
}

async fn handler(dto: Validated[CreateNoteDto]) {
    let x = dto.
    let q = Note.
    let a = issue_token(state.jwt, "1", 
    let count = 42
    let title = "hola"
    let ok_flag = helper_fn(count, title)
}
"#;
        let state = LspState::default();
        let uri = "file:///demo/dot.fr";

        // dto. -> solo campos de CreateNoteDto
        let dto_comps = compute_completions_at(&state, uri, src, 17, 16);
        assert!(dto_comps.iter().any(|c| c["label"] == "title"));
        assert!(dto_comps.iter().any(|c| c["label"] == "archived"));
        assert!(!dto_comps.iter().any(|c| c["label"] == "async fn"));

        // Note. -> métodos ORM de Note
        let note_comps = compute_completions_at(&state, uri, src, 18, 17);
        assert!(note_comps.iter().any(|c| c["label"] == "find"));
        assert!(note_comps.iter().any(|c| c["label"] == "get_or_404"));
        assert!(note_comps.iter().any(|c| c["label"] == "delete_by_id"));

        // Signature help en `issue_token(state.jwt, "1", ` -> activeParameter == 2
        let sig = compute_signature_help(&state, uri, src, 19, 40).unwrap();
        assert_eq!(sig["activeParameter"], 2);
        assert!(sig["signatures"][0]["label"].as_str().unwrap().contains("issue_token"));

        // Inlay hints para `count`, `title`, `ok_flag`
        let hints = compute_inlay_hints(&state, uri, src);
        assert!(hints.iter().any(|h| h["label"] == ": long"));
        assert!(hints.iter().any(|h| h["label"] == ": string"));
        assert!(hints.iter().any(|h| h["label"] == ": bool"));
    }
}
