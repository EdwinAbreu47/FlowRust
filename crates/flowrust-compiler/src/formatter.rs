use crate::{CompileError, parse_source};

/// Valida y formatea código fuente `.fr` con indentación estándar de 4 espacios por bloque `{ }`.
pub fn format_source(source: &str) -> Result<String, CompileError> {
    // Garantiza que el código es sintácticamente válido antes de formatear.
    parse_source(source)?;

    let mut out = String::with_capacity(source.len());
    let mut indent: usize = 0;
    let mut prev_blank = false;

    for raw_line in source.replace("\r\n", "\n").lines() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() {
            if !prev_blank && !out.is_empty() {
                out.push('\n');
                prev_blank = true;
            }
            continue;
        }
        prev_blank = false;

        let leading_closes = trimmed.chars().take_while(|&c| c == '}').count();
        let line_indent = indent.saturating_sub(leading_closes);

        for _ in 0..line_indent {
            out.push_str("    ");
        }
        out.push_str(trimmed);
        out.push('\n');

        let (opens, closes) = count_braces_outside_strings(trimmed);
        indent = indent.saturating_add(opens).saturating_sub(closes);
    }

    while out.ends_with("\n\n") {
        out.pop();
    }
    Ok(out)
}

/// Reorganiza las declaraciones `import "..."` (ordenadas alfabéticamente y sin duplicados)
/// al inicio del archivo (después de comentarios de cabecera) y formatea el código completo.
pub fn organize_and_format_source(source: &str) -> Result<String, CompileError> {
    parse_source(source)?;

    let mut header_comments = Vec::new();
    let mut imports = std::collections::BTreeSet::new();
    let mut body_lines = Vec::new();
    let mut seen_code = false;

    for raw_line in source.replace("\r\n", "\n").lines() {
        let trimmed = raw_line.trim();
        if !seen_code && (trimmed.starts_with('#') || trimmed.starts_with("//")) {
            header_comments.push(trimmed.to_string());
            continue;
        }
        if trimmed.starts_with("import ") {
            imports.insert(trimmed.to_string());
            seen_code = true;
            continue;
        }
        if !trimmed.is_empty() {
            seen_code = true;
        }
        if seen_code {
            body_lines.push(raw_line.to_string());
        }
    }

    let mut reorganized = String::new();
    if !header_comments.is_empty() {
        reorganized.push_str(&header_comments.join("\n"));
        reorganized.push_str("\n\n");
    }
    if !imports.is_empty() {
        for imp in imports {
            reorganized.push_str(&imp);
            reorganized.push('\n');
        }
        reorganized.push('\n');
    }
    reorganized.push_str(&body_lines.join("\n"));

    format_source(&reorganized)
}

fn count_braces_outside_strings(line: &str) -> (usize, usize) {
    let mut opens = 0usize;
    let mut closes = 0usize;
    let mut chars = line.chars().peekable();
    let mut in_str = false;

    while let Some(ch) = chars.next() {
        if in_str {
            if ch == '\\' {
                chars.next();
            } else if ch == '"' {
                in_str = false;
            }
            continue;
        }

        if ch == '#' || (ch == '/' && chars.peek() == Some(&'/')) {
            break;
        }
        if ch == '"' {
            in_str = true;
        } else if ch == '{' {
            opens += 1;
        } else if ch == '}' {
            closes += 1;
        }
    }

    (opens, closes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_flowrust_blocks_consistently() {
        let messy = "struct User{\nid:int\nname:str\n}\n\n\nfn ping(){\nreturn\n}";
        let formatted = format_source(messy).unwrap();
        let expected = "struct User{\n    id:int\n    name:str\n}\n\nfn ping(){\n    return\n}\n";
        assert_eq!(formatted, expected);
    }

    #[test]
    fn organizes_and_deduplicates_imports_before_formatting() {
        let messy = "# Header\nimport \"z.fr\"\nimport \"a.fr\"\nimport \"z.fr\"\nstruct User{\nid:int\n}";
        let out = organize_and_format_source(messy).unwrap();
        assert!(out.starts_with("# Header\n\nimport \"a.fr\"\nimport \"z.fr\"\n\nstruct User{\n    id:int\n}\n"));
    }
}
