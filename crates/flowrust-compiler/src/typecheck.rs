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
            Item::TypeAlias { name, .. } => Some(name.clone()),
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

    // 5. Typechecking profundo de expresiones, retornos, campos, aridad y match exhaustivo
    check_bodies_deep(program, &mut errors);

    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum InferredType {
    Known(String),
    Unknown,
}

struct TypeEnv {
    structs: HashMap<String, HashMap<String, String>>,
    enums: HashMap<String, Vec<String>>,
    functions: HashMap<String, (usize, Option<String>)>,
}

fn canonical_type_name(ty: &TypeExpr) -> Option<String> {
    match ty {
        TypeExpr::Unit => Some("()".to_string()),
        TypeExpr::Named { path, .. } => path.last().cloned(),
        TypeExpr::Tuple(_) => None,
    }
}

fn check_bodies_deep(program: &Program, errors: &mut Vec<TypeDiagnostic>) {
    let mut env = TypeEnv {
        structs: HashMap::new(),
        enums: HashMap::new(),
        functions: HashMap::new(),
    };

    for item in &program.items {
        match &item.node {
            Item::Struct(s) => {
                let fields = s
                    .fields
                    .iter()
                    .filter_map(|f| {
                        canonical_type_name(&f.node.ty.node).map(|t| (f.node.name.clone(), t))
                    })
                    .collect();
                env.structs.insert(s.name.clone(), fields);
            }
            Item::Entity(e) => {
                let fields = e
                    .fields
                    .iter()
                    .filter_map(|f| {
                        canonical_type_name(&f.node.ty.node).map(|t| (f.node.name.clone(), t))
                    })
                    .collect();
                env.structs.insert(e.name.clone(), fields);
            }
            Item::Enum(e) => {
                let variants = e
                    .variants
                    .iter()
                    .map(|v| match v {
                        EnumVariant::Unit(n) => n.clone(),
                        EnumVariant::Tuple { name, .. } => name.clone(),
                        EnumVariant::Struct { name, .. } => name.clone(),
                    })
                    .collect();
                env.enums.insert(e.name.clone(), variants);
            }
            Item::Function(f) => {
                let param_count = f
                    .sig
                    .params
                    .iter()
                    .filter(|p| !matches!(p.node, Param::SelfParam { .. }))
                    .count();
                let ret = f
                    .sig
                    .return_type
                    .as_ref()
                    .and_then(|t| canonical_type_name(&t.node));
                env.functions.insert(f.sig.name.clone(), (param_count, ret));
            }
            _ => {}
        }
    }

    for item in &program.items {
        match &item.node {
            Item::Function(f) => check_function_body(&env, f, errors),
            Item::Impl(imp) => {
                for sub in &imp.items {
                    if let ImplItem::Function(f) = &sub.node {
                        check_function_body(&env, f, errors);
                    }
                }
            }
            Item::Mod(m) => {
                for sub in &m.items {
                    if let Item::Function(f) = &sub.node {
                        check_function_body(&env, f, errors);
                    }
                }
            }
            _ => {}
        }
    }
}

fn check_function_body(env: &TypeEnv, f: &FnDecl, errors: &mut Vec<TypeDiagnostic>) {
    let mut scopes: Vec<HashMap<String, InferredType>> = vec![HashMap::new()];
    for p in &f.sig.params {
        if let Param::Typed { pattern, ty } = &p.node {
            let t = canonical_type_name(&ty.node)
                .map(InferredType::Known)
                .unwrap_or(InferredType::Unknown);
            bind_param_pattern(pattern, t, &mut scopes[0]);
        }
    }
    let expected_ret = f
        .sig
        .return_type
        .as_ref()
        .and_then(|t| canonical_type_name(&t.node));
    check_block(env, &f.body, expected_ret.as_deref(), &mut scopes, errors);
}

fn bind_param_pattern(
    pattern: &ParamPattern,
    ty: InferredType,
    scope: &mut HashMap<String, InferredType>,
) {
    match pattern {
        ParamPattern::Ident { name, .. } => {
            scope.insert(name.clone(), ty);
        }
        ParamPattern::TupleStruct { inner, .. } => {
            bind_param_pattern(inner, InferredType::Unknown, scope);
        }
    }
}

fn check_block(
    env: &TypeEnv,
    block: &[Spanned<Stmt>],
    expected_ret: Option<&str>,
    scopes: &mut Vec<HashMap<String, InferredType>>,
    errors: &mut Vec<TypeDiagnostic>,
) {
    scopes.push(HashMap::new());
    for stmt in block {
        match &stmt.node {
            Stmt::Let {
                name, ty, value, ..
            } => {
                let inferred = infer_expr(env, value, scopes, errors);
                let final_ty = if let Some(ann) = ty {
                    if let Some(expected) = canonical_type_name(&ann.node) {
                        if let InferredType::Known(actual) = &inferred
                            && !types_compatible(&expected, actual)
                        {
                            errors.push(TypeDiagnostic {
                                line: value.span.line,
                                col: value.span.col,
                                message: format!(
                                    "Incompatibilidad de tipos en 'let {name}': se esperaba '{expected}' pero se encontró '{actual}'"
                                ),
                            });
                        }
                        InferredType::Known(expected)
                    } else {
                        inferred
                    }
                } else {
                    inferred
                };
                if let Some(top) = scopes.last_mut() {
                    top.insert(name.clone(), final_ty);
                }
            }
            Stmt::Return(Some(expr)) => {
                let actual = infer_expr(env, expr, scopes, errors);
                if let (Some(exp), InferredType::Known(act)) = (expected_ret, &actual)
                    && is_scalar_type(exp)
                    && !types_compatible(exp, act)
                {
                    errors.push(TypeDiagnostic {
                        line: expr.span.line,
                        col: expr.span.col,
                        message: format!(
                            "Tipo de retorno incompatible: la función espera '{exp}' pero retorna '{act}'"
                        ),
                    });
                }
            }
            Stmt::Return(None) => {}
            Stmt::If {
                condition,
                then_block,
                else_block,
            } => {
                let cond_ty = infer_expr(env, condition, scopes, errors);
                if let InferredType::Known(t) = cond_ty
                    && t != "bool"
                {
                    errors.push(TypeDiagnostic {
                        line: condition.span.line,
                        col: condition.span.col,
                        message: format!("La condición de 'if' debe ser 'bool', se encontró '{t}'"),
                    });
                }
                check_block(env, then_block, expected_ret, scopes, errors);
                if let Some(eb) = else_block {
                    check_block(env, eb, expected_ret, scopes, errors);
                }
            }
            Stmt::While { condition, body } => {
                let _ = infer_expr(env, condition, scopes, errors);
                check_block(env, body, expected_ret, scopes, errors);
            }
            Stmt::For { var, iter, body } => {
                let _ = infer_expr(env, iter, scopes, errors);
                scopes.push(HashMap::new());
                if let Some(top) = scopes.last_mut() {
                    top.insert(var.clone(), InferredType::Unknown);
                }
                check_block(env, body, expected_ret, scopes, errors);
                scopes.pop();
            }
            Stmt::Match { scrutinee, arms } => {
                let scr_ty = infer_expr(env, scrutinee, scopes, errors);
                if let InferredType::Known(enum_name) = scr_ty
                    && let Some(variants) = env.enums.get(&enum_name)
                {
                    let has_wildcard = arms.iter().any(|a| a.pattern.trim() == "_");
                    if !has_wildcard {
                        let missing: Vec<&String> = variants
                            .iter()
                            .filter(|v| {
                                !arms.iter().any(|a| {
                                    let pat = a.pattern.trim();
                                    pat == v.as_str()
                                        || pat.ends_with(&format!(".{v}"))
                                        || pat.ends_with(&format!("::{v}"))
                                        || pat.starts_with(&format!("{enum_name}.{v}("))
                                        || pat.starts_with(&format!("{enum_name}::{v}("))
                                })
                            })
                            .collect();
                        if !missing.is_empty() {
                            let list = missing
                                .iter()
                                .map(|s| s.as_str())
                                .collect::<Vec<_>>()
                                .join(", ");
                            errors.push(TypeDiagnostic {
                                line: stmt.span.line,
                                col: stmt.span.col,
                                message: format!(
                                    "El 'match' sobre enum '{enum_name}' no es exhaustivo; falta(n): {list}"
                                ),
                            });
                        }
                    }
                }
                for arm in arms {
                    match &arm.body {
                        MatchBody::Expr(e) => {
                            let _ = infer_expr(env, e, scopes, errors);
                        }
                        MatchBody::Return(Some(e)) => {
                            let _ = infer_expr(env, e, scopes, errors);
                        }
                        MatchBody::Return(None) => {}
                        MatchBody::Block(b) => check_block(env, b, expected_ret, scopes, errors),
                    }
                }
            }
            Stmt::Expr(expr) => {
                let _ = infer_expr(env, expr, scopes, errors);
            }
        }
    }
    scopes.pop();
}

fn infer_expr(
    env: &TypeEnv,
    expr: &Spanned<Expr>,
    scopes: &[HashMap<String, InferredType>],
    errors: &mut Vec<TypeDiagnostic>,
) -> InferredType {
    match &expr.node {
        Expr::Unit => InferredType::Known("()".to_string()),
        Expr::Int(_) => InferredType::Known("int".to_string()),
        Expr::Float(_) => InferredType::Known("float".to_string()),
        Expr::Str(_) | Expr::FStr(_) => InferredType::Known("str".to_string()),
        Expr::Bool(_) => InferredType::Known("bool".to_string()),
        Expr::List(_) => InferredType::Known("list".to_string()),
        Expr::Ident(name) => lookup_var(scopes, name),
        Expr::StructInit { path, fields, .. } => {
            for f in fields {
                let _ = infer_expr(env, &f.value, scopes, errors);
            }
            path.last()
                .cloned()
                .map(InferredType::Known)
                .unwrap_or(InferredType::Unknown)
        }
        Expr::Field { receiver, field } => {
            let rec_ty = infer_expr(env, receiver, scopes, errors);
            if let InferredType::Known(struct_name) = rec_ty
                && let Some(fields_map) = env.structs.get(&struct_name)
            {
                if let Some(ft) = fields_map.get(field) {
                    return InferredType::Known(ft.clone());
                } else {
                    errors.push(TypeDiagnostic {
                        line: expr.span.line,
                        col: expr.span.col,
                        message: format!(
                            "El campo '{field}' no existe en '{struct_name}'"
                        ),
                    });
                }
            }
            InferredType::Unknown
        }
        Expr::Unary { op, expr: inner } => {
            let t = infer_expr(env, inner, scopes, errors);
            if *op == UnaryOp::Not {
                if let InferredType::Known(ref ty) = t
                    && ty != "bool"
                {
                    errors.push(TypeDiagnostic {
                        line: expr.span.line,
                        col: expr.span.col,
                        message: format!("El operador 'not' requiere 'bool', se encontró '{ty}'"),
                    });
                }
                return InferredType::Known("bool".to_string());
            }
            t
        }
        Expr::Binary { left, op, right } => {
            let lt = infer_expr(env, left, scopes, errors);
            let rt = infer_expr(env, right, scopes, errors);
            match op {
                BinaryOp::NullCoalesce => rt,
                BinaryOp::And
                | BinaryOp::Or
                | BinaryOp::Eq
                | BinaryOp::NotEq
                | BinaryOp::Lt
                | BinaryOp::LtEq
                | BinaryOp::Gt
                | BinaryOp::GtEq => InferredType::Known("bool".to_string()),
                BinaryOp::Add | BinaryOp::Sub | BinaryOp::Mul | BinaryOp::Div | BinaryOp::Mod => {
                    match (&lt, &rt) {
                        (InferredType::Known(a), InferredType::Known(b)) => {
                            if a == "float" || b == "float" {
                                if is_numeric_type(a) && is_numeric_type(b) {
                                    InferredType::Known("float".to_string())
                                } else {
                                    errors.push(TypeDiagnostic {
                                        line: expr.span.line,
                                        col: expr.span.col,
                                        message: format!("Operación aritmética inválida entre '{a}' y '{b}'"),
                                    });
                                    InferredType::Unknown
                                }
                            } else if a == "int" && b == "int" {
                                InferredType::Known("int".to_string())
                            } else if a == "str" && b == "str" && *op == BinaryOp::Add {
                                InferredType::Known("str".to_string())
                            } else {
                                errors.push(TypeDiagnostic {
                                    line: expr.span.line,
                                    col: expr.span.col,
                                    message: format!("Operación aritmética inválida entre '{a}' y '{b}'"),
                                });
                                InferredType::Unknown
                            }
                        }
                        _ => InferredType::Unknown,
                    }
                }
            }
        }
        Expr::Call { callee, args } => {
            for a in args {
                let _ = infer_expr(env, a, scopes, errors);
            }
            if let Expr::Ident(fn_name) = &callee.node
                && let Some((expected_count, ret_ty)) = env.functions.get(fn_name)
            {
                if args.len() != *expected_count {
                    errors.push(TypeDiagnostic {
                        line: expr.span.line,
                        col: expr.span.col,
                        message: format!(
                            "La función '{fn_name}' espera {expected_count} argumento(s), pero recibió {}",
                            args.len()
                        ),
                    });
                }
                return ret_ty
                    .clone()
                    .map(InferredType::Known)
                    .unwrap_or(InferredType::Unknown);
            }
            InferredType::Unknown
        }
        Expr::MethodCall { receiver, args, .. } => {
            let _ = infer_expr(env, receiver, scopes, errors);
            for a in args {
                let _ = infer_expr(env, a, scopes, errors);
            }
            InferredType::Unknown
        }
        Expr::Ref(inner) | Expr::Await(inner) | Expr::Try(inner) => {
            infer_expr(env, inner, scopes, errors)
        }
        Expr::Index { target, index } => {
            let _ = infer_expr(env, target, scopes, errors);
            let _ = infer_expr(env, index, scopes, errors);
            InferredType::Unknown
        }
        Expr::Tuple(items) => {
            for it in items {
                let _ = infer_expr(env, it, scopes, errors);
            }
            InferredType::Unknown
        }
        _ => InferredType::Unknown,
    }
}

fn lookup_var(scopes: &[HashMap<String, InferredType>], name: &str) -> InferredType {
    for scope in scopes.iter().rev() {
        if let Some(t) = scope.get(name) {
            return t.clone();
        }
    }
    InferredType::Unknown
}

fn is_scalar_type(t: &str) -> bool {
    matches!(
        t,
        "int" | "long" | "byte" | "float" | "double" | "decimal" | "number" | "str" | "string" | "bool"
    )
}

fn is_numeric_type(t: &str) -> bool {
    matches!(
        t,
        "int" | "long" | "byte" | "float" | "double" | "decimal" | "number" | "i64" | "i32" | "u64" | "u8" | "usize" | "f64" | "f32"
    )
}

fn normalize_type_alias(t: &str) -> &str {
    match t {
        "long" | "i64" => "int",
        "byte" | "u8" => "byte",
        "double" | "decimal" | "number" | "f64" => "float",
        "string" | "String" => "str",
        "void" => "()",
        "List" | "Array" => "list",
        "Map" | "Dict" | "Dictionary" => "map",
        "Uuid" => "Guid",
        _ => t,
    }
}

fn types_compatible(expected: &str, actual: &str) -> bool {
    let e = normalize_type_alias(expected);
    let a = normalize_type_alias(actual);
    e == a || (e == "byte" && a == "int") || (e == "int" && a == "byte")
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

    #[test]
    fn deep_typechecker_catches_expression_return_field_arity_and_match_errors() {
        let src = r#"
enum Color {
    Red,
    Green,
    Blue,
}

struct UserDto {
    id: int
    name: str
}

fn helper(a: int, b: int) -> int {
    return a + b
}

fn bad_fn(u: UserDto, c: Color) -> int {
    let x: int = "no_soy_int"
    let _bad_field = u.nonexistent
    let _bad_call = helper(1)
    match c {
        Color.Red => return 1
    }
    return "retorno_invalido"
}
"#;
        let program = parse_source(src).unwrap();
        let errs = check_program(&program).unwrap_err();
        assert_eq!(errs.len(), 5);
    }
}
