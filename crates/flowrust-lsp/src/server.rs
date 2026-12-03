use std::collections::HashMap;

use flowrust_compiler::{
    CompileError,
    ast::Item,
    formatter,
    parse_source,
    typecheck,
};
use serde_json::{Value, json};

#[derive(Default)]
pub struct LspState {
    pub documents: HashMap<String, String>,
}

/// Calcula diagnósticos LSP (sintaxis + typecheck) para un documento `.fr`.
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
        ("validator", "Bloque FluentValidation para un DTO"),
        ("rule_for", "Regla fluida para un campo dentro de validator"),
        ("when", "Condición de ejecución para reglas de validación"),
        ("unless", "Condición inversa para reglas de validación"),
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
        ("float", "Flotante de 64 bits (f64)"),
        ("str", "Cadena UTF-8 (String)"),
        ("bool", "Booleano (true/false)"),
        ("list[T]", "Lista dinámica (Vec<T>)"),
        ("map[K, V]", "Mapa hash (HashMap<K, V>)"),
        ("Option[T]", "Valor opcional"),
        ("Result[T, E]", "Resultado con error explícito"),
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

    if let Ok(program) = parse_source(text) {
        for item in &program.items {
            match &item.node {
                Item::Entity(e) => items.push(json!({ "label": e.name, "kind": 7, "detail": "Entity" })),
                Item::Struct(s) => items.push(json!({ "label": s.name, "kind": 22, "detail": "Struct / DTO" })),
                Item::Enum(e) => items.push(json!({ "label": e.name, "kind": 13, "detail": "Enum" })),
                Item::Interface(i) => items.push(json!({ "label": i.name, "kind": 8, "detail": "Interface" })),
                Item::Function(f) => items.push(json!({ "label": f.sig.name, "kind": 3, "detail": "Function" })),
                _ => {}
            }
        }
    }

    items
}

/// Calcula información `hover` para el token bajo `(line, character)` (base 0).
pub fn compute_hover(text: &str, line: usize, character: usize) -> Option<Value> {
    let line_str = text.lines().nth(line)?;
    let word = extract_word_at(line_str, character)?;

    let doc = match word.as_str() {
        "int" => Some("`int` → `i64` (entero de 64 bits)"),
        "float" => Some("`float` → `f64` (flotante de 64 bits)"),
        "str" => Some("`str` → `String` (`&str` cuando se pasa con `ref`)"),
        "bool" => Some("`bool` → booleano estándar"),
        "AuthUser" => Some("Extractor JWT de FlowRust. Responde `401 Unauthorized` con `ApiError` si falta el token o es inválido."),
        "ValidatedJson" => Some("Extractor JSON de Axum que ejecuta `T::validate()`. Responde `422` si falla la validación."),
        "validator" => Some("Bloque FluentValidation (`validator MiValidator for MiDto { rule_for(campo)... }`)."),
        "rule_for" => Some("Inicia una cadena de reglas FluentValidation sobre un campo del DTO."),
        "ApiError" => Some("Error HTTP unificado de FlowRust serializado como `{ codigo, mensaje, detalles }`."),
        "Mediator" => Some("Despachador modular de `Command` y `Query` (`Mediator.new()`)."),
        "Page" => Some("Respuesta paginada `Page[T]` (`items`, `total`, `page`, `per_page`, `total_pages`)."),
        _ => None,
    };

    if let Some(d) = doc {
        return Some(json!({ "contents": { "kind": "markdown", "value": d } }));
    }

    if let Ok(program) = parse_source(text) {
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
                _ => {}
            }
        }
    }

    None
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
}
