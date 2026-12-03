use std::collections::{HashMap, HashSet};

use crate::ast::*;
use crate::span::Spanned;

/// Diagnóstico semántico previo a `rustc`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TypeDiagnostic {
    pub line: usize,
    pub col: usize,
    pub message: String,
}

impl std::fmt::Display for TypeDiagnostic {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "[línea {}, col {}] Error semántico: {}",
            self.line, self.col, self.message
        )
    }
}

/// Ejecuta validaciones semánticas tempranas sobre el `Program` AST:
/// - Nombres duplicados de `entity`, `struct`, `enum` e `interface`.
/// - Referencias de relaciones `@has_many` / `@belongs_to` a entidades existentes.
/// - Colisiones de rutas HTTP `(método, ruta_completa)`.
/// - `@require_role(...)` sin parámetro `AuthUser`.
pub fn check_program(program: &Program) -> Result<(), Vec<TypeDiagnostic>> {
    let mut errors = Vec::new();
    let mut declared_types: HashMap<String, (usize, usize)> = HashMap::new();
    let mut declared_entities: HashSet<String> = HashSet::new();

    // 1. Registrar declaraciones principales y detectar duplicados
    for item in &program.items {
        let name = match &item.node {
            Item::Entity(e) => {
                declared_entities.insert(e.name.clone());
                Some(e.name.clone())
            }
            Item::Struct(s) => Some(s.name.clone()),
            Item::Enum(e) => Some(e.name.clone()),
            Item::Interface(i) => Some(i.name.clone()),
            Item::Validator(v) => Some(v.name.clone()),
            _ => None,
        };

        if let Some(n) = name {
            if let Some(&(prev_l, _)) = declared_types.get(&n) {
                errors.push(TypeDiagnostic {
                    line: item.span.line,
                    col: item.span.col,
                    message: format!("Tipo '{n}' ya fue declarado previamente en la línea {prev_l}"),
                });
            } else {
                declared_types.insert(n, (item.span.line, item.span.col));
            }
        }
    }

    // 2. Validar relaciones en entidades
    for item in &program.items {
        if let Item::Entity(e) = &item.node {
            for f in &e.fields {
                for attr in &f.node.attrs {
                    if (attr.node.name == "has_many" || attr.node.name == "belongs_to")
                        && let Some(target) = find_named_str(&attr.node, "entity")
                            .or_else(|| find_pos_str(&attr.node))
                        && !declared_entities.contains(&target)
                    {
                        errors.push(TypeDiagnostic {
                            line: attr.span.line,
                            col: attr.span.col,
                            message: format!(
                                "La relación '@{}' en '{}.{}' referencia a la entidad inexistente '{target}'",
                                attr.node.name, e.name, f.node.name
                            ),
                        });
                    }
                }
            }
        }
    }

    // 3. Validar rutas duplicadas y @require_role sin AuthUser
    let mut seen_routes: HashSet<(String, String)> = HashSet::new();
    for item in &program.items {
        if let Item::Mod(m) = &item.node
            && let Some(prefix) = find_pos_str_in_attrs(&m.attrs, "group")
        {
            for sub in &m.items {
                if let Item::Function(f) = &sub.node {
                    for method in ["get", "post", "patch", "delete"] {
                        if let Some(sub_path) = find_pos_str_in_attrs(&f.sig.attrs, method) {
                            let full = join_paths(&prefix, &sub_path);
                            let key = (method.to_uppercase(), full.clone());
                            if !seen_routes.insert(key) {
                                errors.push(TypeDiagnostic {
                                    line: sub.span.line,
                                    col: sub.span.col,
                                    message: format!(
                                        "Ruta HTTP duplicada: {} {}",
                                        method.to_uppercase(),
                                        full
                                    ),
                                });
                            }
                        }
                    }

                    if let Some(role_attr) = f.sig.attrs.iter().find(|a| a.node.name == "require_role") {
                        let has_auth = f.sig.params.iter().any(|p| match &p.node {
                            Param::Typed { ty, .. } => matches!(
                                &ty.node,
                                TypeExpr::Named { path, .. } if path.last().map(String::as_str) == Some("AuthUser")
                            ),
                            _ => false,
                        });
                        if !has_auth {
                            errors.push(TypeDiagnostic {
                                line: role_attr.span.line,
                                col: role_attr.span.col,
                                message: format!(
                                    "@require_role en '{}' requiere un parámetro de tipo AuthUser",
                                    f.sig.name
                                ),
                            });
                        }
                    }
                }
            }
        }
    }

    // 4. Validar bloques `validator ... for ...`
    let mut struct_fields: HashMap<String, HashSet<String>> = HashMap::new();
    for item in &program.items {
        match &item.node {
            Item::Struct(s) => {
                struct_fields.insert(
                    s.name.clone(),
                    s.fields.iter().map(|f| f.node.name.clone()).collect(),
                );
            }
            Item::Entity(e) => {
                struct_fields.insert(
                    e.name.clone(),
                    e.fields.iter().map(|f| f.node.name.clone()).collect(),
                );
            }
            _ => {}
        }
    }
    for item in &program.items {
        if let Item::Validator(v) = &item.node {
            if let Some(fields) = struct_fields.get(&v.target) {
                check_validator_rules(&v.name, &v.target, &v.rules, fields, &mut errors);
            } else {
                errors.push(TypeDiagnostic {
                    line: item.span.line,
                    col: item.span.col,
                    message: format!(
                        "El validator '{}' apunta al tipo inexistente '{}'",
                        v.name, v.target
                    ),
                });
            }
        }
    }

    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

fn check_validator_rules(
    validator_name: &str,
    target_name: &str,
    rules: &[Spanned<ValidatorRule>],
    fields: &HashSet<String>,
    errors: &mut Vec<TypeDiagnostic>,
) {
    for rule in rules {
        match &rule.node {
            ValidatorRule::RuleFor { field, .. } => {
                if !fields.contains(field.as_str()) {
                    errors.push(TypeDiagnostic {
                        line: rule.span.line,
                        col: rule.span.col,
                        message: format!(
                            "La regla 'rule_for({field})' en '{validator_name}' referencia un campo inexistente en '{target_name}'"
                        ),
                    });
                }
            }
            ValidatorRule::When { rules: nested, .. }
            | ValidatorRule::Unless { rules: nested, .. } => {
                check_validator_rules(validator_name, target_name, nested, fields, errors);
            }
        }
    }
}

fn find_pos_str(attr: &Attribute) -> Option<String> {
    match attr.args.first() {
        Some(AttrArg::Positional(e)) => match &e.node {
            Expr::Str(s) => Some(s.clone()),
            _ => None,
        },
        _ => None,
    }
}

fn find_named_str(attr: &Attribute, key: &str) -> Option<String> {
    for arg in &attr.args {
        if let AttrArg::Named { key: k, value } = arg
            && k == key
            && let Expr::Str(s) = &value.node
        {
            return Some(s.clone());
        }
    }
    None
}

fn find_pos_str_in_attrs(attrs: &[crate::span::Spanned<Attribute>], name: &str) -> Option<String> {
    attrs
        .iter()
        .find(|a| a.node.name == name)
        .and_then(|a| find_pos_str(&a.node))
}

fn join_paths(prefix: &str, sub: &str) -> String {
    let p = prefix.trim_end_matches('/');
    if sub == "/" || sub.is_empty() {
        if p.is_empty() { "/".to_string() } else { p.to_string() }
    } else if sub.starts_with('/') {
        format!("{p}{sub}")
    } else {
        format!("{p}/{sub}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse_source;

    #[test]
    fn tasks_api_passes_semantic_typecheck() {
        let src = include_str!("../../../examples/tasks_api/src/main.fr");
        let program = parse_source(src).unwrap();
        assert!(check_program(&program).is_ok());
    }

    #[test]
    fn detects_duplicate_types_broken_relations_and_missing_auth_user() {
        let src = r#"
struct Item { id: int }
struct Item { id: int }

@table("tasks")
entity Task {
    @primary_key
    id: int
    @belongs_to(entity = "MissingUser", from = "owner_id", to = "id")
    owner: Option[MissingUser]
}

@group("/api")
mod routes {
    @get("/ping")
    @require_role("admin")
    async fn ping() -> Result[StatusCode, ApiError] {
        return Ok(StatusCode.OK)
    }

    @get("/ping")
    async fn ping2() -> Result[StatusCode, ApiError] {
        return Ok(StatusCode.OK)
    }
}
"#;
        let program = parse_source(src).unwrap();
        let errs = check_program(&program).unwrap_err();
        assert_eq!(errs.len(), 4);
    }

    #[test]
    fn validates_fluent_validator_target_and_fields() {
        let src = r#"
struct CreateDto {
    title: str
}

validator CreateValidator for CreateDto {
    rule_for(missing_field).not_empty()
}

validator GhostValidator for MissingDto {
    rule_for(x).not_empty()
}
"#;
        let program = parse_source(src).unwrap();
        let errs = check_program(&program).unwrap_err();
        assert_eq!(errs.len(), 2);
    }
}
