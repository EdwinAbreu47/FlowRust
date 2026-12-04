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
        ("ApiResult", "Respuesta JSON tipada `Result<Json<T>, ApiError>`"),
        ("ApiCreated", "Respuesta `201 Created` tipada `Result<(StatusCode, Json<T>), ApiError>`"),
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
        ("ApiResult[T]", "Alias de Result[Json[T], ApiError]"),
        ("ApiCreated[T]", "Alias de Result[(StatusCode, Json[T]), ApiError]"),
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
        "ApiError" => Some("Error HTTP unificado de FlowRust serializado como `{ codigo, mensaje, detalles }`."),
        "ApiResult" => Some("Alias de `Result[Json[T], ApiError]` para respuestas JSON `200 OK` (útil con `ok(data)`)."),
        "ApiCreated" => Some("Alias de `Result[(StatusCode, Json[T]), ApiError]` para respuestas `201 Created` (útil con `created(data)`)."),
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

    let mut file_sources: Vec<(String, String)> = Vec::new();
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
}
