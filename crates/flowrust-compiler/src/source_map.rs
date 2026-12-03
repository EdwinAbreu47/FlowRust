use serde_json::Value;

use crate::ast::{Item, Program};

/// Relación entre una línea generada en Rust y su origen en `.fr`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceMapping {
    pub rs_line: usize,
    pub fr_line: usize,
    pub fr_col: usize,
    pub symbol: String,
}

/// Tabla de mapeo de líneas generadas en Rust hacia líneas originales en `.fr`.
#[derive(Debug, Clone, Default)]
pub struct SourceMap {
    pub mappings: Vec<SourceMapping>,
}

impl SourceMap {
    /// Construye el `SourceMap` alineando declaraciones del AST con el código Rust emitido.
    pub fn build(program: &Program, rust_code: &str) -> Self {
        let rs_lines: Vec<&str> = rust_code.lines().collect();
        let mut mappings = Vec::new();

        for item in &program.items {
            let (needle, symbol) = match &item.node {
                Item::Entity(e) => (
                    format!("pub mod {} {{", to_snake_case(&e.name)),
                    format!("entity {}", e.name),
                ),
                Item::Struct(s) => (
                    format!("pub struct {} {{", s.name),
                    format!("struct {}", s.name),
                ),
                Item::Enum(e) => (
                    format!("pub enum {} {{", e.name),
                    format!("enum {}", e.name),
                ),
                Item::Interface(i) => (
                    format!("pub trait {}: Send + Sync {{", i.name),
                    format!("interface {}", i.name),
                ),
                Item::Mod(m) => (
                    format!("pub mod {} {{", m.name),
                    format!("mod {}", m.name),
                ),
                Item::Function(f) => {
                    let prefix = if f.sig.is_async {
                        format!("async fn {}(", f.sig.name)
                    } else {
                        format!("fn {}(", f.sig.name)
                    };
                    (prefix, format!("fn {}", f.sig.name))
                }
                _ => continue,
            };

            if let Some(idx) = rs_lines.iter().position(|line| line.trim_start().starts_with(&needle)) {
                mappings.push(SourceMapping {
                    rs_line: idx + 1,
                    fr_line: item.span.line,
                    fr_col: item.span.col,
                    symbol,
                });
            }

            if let Item::Mod(m) = &item.node {
                for sub in &m.items {
                    if let Item::Function(f) = &sub.node {
                        let sig_prefix = if f.sig.is_async {
                            format!("pub async fn {}(", f.sig.name)
                        } else {
                            format!("pub fn {}(", f.sig.name)
                        };
                        if let Some(idx) = rs_lines
                            .iter()
                            .position(|line| line.trim_start().starts_with(&sig_prefix))
                        {
                            mappings.push(SourceMapping {
                                rs_line: idx + 1,
                                fr_line: sub.span.line,
                                fr_col: sub.span.col,
                                symbol: format!("{}::{}", m.name, f.sig.name),
                            });
                        }
                    }
                }
            }
        }

        mappings.sort_by_key(|m| m.rs_line);
        Self { mappings }
    }

    /// Encuentra el mapeo más cercano igual o anterior a `rs_line`.
    pub fn resolve_rs_line(&self, rs_line: usize) -> Option<&SourceMapping> {
        self.mappings
            .iter()
            .rfind(|m| m.rs_line <= rs_line)
    }
}

/// Parsea líneas JSON de `cargo build --message-format=json` y traduce errores de `rustc`
/// a ubicaciones `.fr` usando `SourceMap`.
pub fn translate_cargo_json_errors(
    json_output: &str,
    source_map: &SourceMap,
    fr_path: &str,
) -> Vec<String> {
    let mut translated = Vec::new();
    for line in json_output.lines() {
        let Ok(val) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        if val.get("reason").and_then(Value::as_str) != Some("compiler-message") {
            continue;
        }
        let Some(msg_obj) = val.get("message") else {
            continue;
        };
        if msg_obj.get("level").and_then(Value::as_str) != Some("error") {
            continue;
        }
        let text = msg_obj
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("Error de compilación Rust");
        let rs_line = msg_obj
            .get("spans")
            .and_then(Value::as_array)
            .and_then(|arr| arr.first())
            .and_then(|sp| sp.get("line_start"))
            .and_then(Value::as_u64)
            .map(|n| n as usize);

        if let Some(rline) = rs_line
            && let Some(mapped) = source_map.resolve_rs_line(rline)
        {
            translated.push(format!(
                "[{fr_path}:{}:{} (cerca de '{}', rust línea {rline})] {text}",
                mapped.fr_line, mapped.fr_col, mapped.symbol
            ));
        } else {
            translated.push(format!("[{fr_path}] {text}"));
        }
    }
    translated
}

fn to_snake_case(s: &str) -> String {
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if ch.is_uppercase() {
            if i > 0 {
                out.push('_');
            }
            for lc in ch.to_lowercase() {
                out.push(lc);
            }
        } else {
            out.push(ch);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{codegen::generate_rust, parse_source};

    #[test]
    fn maps_rust_lines_back_to_fr_symbols() {
        let src = include_str!("../../../examples/tasks_api/src/main.fr");
        let program = parse_source(src).unwrap();
        let rust = generate_rust(&program).unwrap();
        let sm = SourceMap::build(&program, &rust);

        assert!(!sm.mappings.is_empty());
        let sample = sm.mappings.last().unwrap();
        let resolved = sm.resolve_rs_line(sample.rs_line + 1).unwrap();
        assert_eq!(resolved.fr_line, sample.fr_line);
    }

    #[test]
    fn translates_rustc_json_message_to_fr_line() {
        let src = "struct Demo {\n    id: int\n}\n";
        let program = parse_source(src).unwrap();
        let rust = generate_rust(&program).unwrap();
        let sm = SourceMap::build(&program, &rust);
        let rs_line = sm.mappings[0].rs_line;

        let fake_json = format!(
            r#"{{"reason":"compiler-message","message":{{"level":"error","message":"mismatched types","spans":[{{"line_start":{rs_line}}}]}}}}"#
        );
        let errors = translate_cargo_json_errors(&fake_json, &sm, "src/main.fr");
        assert_eq!(errors.len(), 1);
        assert!(errors[0].contains("src/main.fr:1:1"));
        assert!(errors[0].contains("struct Demo"));
    }
}
