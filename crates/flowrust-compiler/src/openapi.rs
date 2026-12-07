use std::collections::BTreeMap;

use crate::ast::*;

/// Genera una especificación OpenAPI 3.1 en formato JSON directamente desde el AST.
pub fn generate_openapi_json(program: &Program, title: &str, version: &str) -> String {
    let mut schemas = Vec::new();
    let mut struct_map: BTreeMap<String, &StructDecl> = BTreeMap::new();

    for item in &program.items {
        if let Item::Struct(s) = &item.node {
            struct_map.insert(s.name.clone(), s);
            let is_service = s.fields.iter().any(|f| {
                let head = type_head(&f.node.ty.node);
                matches!(
                    head.as_str(),
                    "Arc" | "DatabaseConnection" | "Mediator" | "JwtConfig"
                )
            });
            if !is_service {
                schemas.push(emit_struct_schema(s));
            }
        } else if let Item::Enum(e) = &item.node {
            let unit_names: Vec<String> = e
                .variants
                .iter()
                .filter_map(|v| match v {
                    EnumVariant::Unit(name) => Some(json_str(name)),
                    _ => None,
                })
                .collect();
            if unit_names.len() == e.variants.len() && !unit_names.is_empty() {
                schemas.push(format!(
                    "    {}: {{ \"type\": \"string\", \"enum\": [{}] }}",
                    json_str(&e.name),
                    unit_names.join(", ")
                ));
            }
        }
    }

    schemas.push(
        r#"    "ApiError": {
      "type": "object",
      "properties": {
        "success": { "type": "boolean" },
        "codigo": { "type": "string" },
        "message": { "type": "string" },
        "mensaje": { "type": "string" },
        "detalles": { "type": "object" }
      },
      "required": ["success", "codigo", "message", "mensaje"]
    }"#
        .to_string(),
    );

    // Agrupar operaciones por path completo
    let mut paths: BTreeMap<String, Vec<String>> = BTreeMap::new();

    for item in &program.items {
        if let Item::Mod(m) = &item.node
            && let Some(group_prefix) = find_string_attr(&m.attrs, "group")
        {
            for sub in &m.items {
                if let Item::Function(f) = &sub.node {
                    for method in ["get", "post", "patch", "delete"] {
                        if let Some(sub_path) = find_string_attr(&f.sig.attrs, method) {
                            let full_path = join_paths(&group_prefix, &sub_path);
                            let tag = resolve_operation_tag(m, &group_prefix, f);
                            let op = emit_operation(&tag, method, f, &struct_map);
                            paths.entry(full_path).or_default().push(op);
                        }
                    }
                }
            }
        }
    }

    let paths_json = paths
        .into_iter()
        .map(|(path, ops)| {
            format!(
                "    {}: {{\n{}\n    }}",
                json_str(&path),
                ops.join(",\n")
            )
        })
        .collect::<Vec<_>>()
        .join(",\n");

    format!(
        r#"{{
  "openapi": "3.1.0",
  "info": {{
    "title": {},
    "version": {}
  }},
  "paths": {{
{}
  }},
  "components": {{
    "securitySchemes": {{
      "bearerAuth": {{
        "type": "http",
        "scheme": "bearer",
        "bearerFormat": "JWT"
      }}
    }},
    "schemas": {{
{}
    }}
  }}
}}"#,
        json_str(title),
        json_str(version),
        paths_json,
        schemas.join(",\n")
    )
}

fn emit_struct_schema(s: &StructDecl) -> String {
    let mut props = Vec::new();
    let mut required = Vec::new();

    for f in &s.fields {
        let is_opt = type_head(&f.node.ty.node) == "Option";
        if !is_opt {
            required.push(json_str(&f.node.name));
        }

        let mut schema_fields = type_to_json_schema_parts(&f.node.ty.node);
        for attr in &f.node.attrs {
            match attr.node.name.as_str() {
                "min_len" => {
                    if let Some(AttrArg::Positional(e)) = attr.node.args.first()
                        && let Expr::Int(n) = e.node
                    {
                        schema_fields.push(format!("\"minLength\": {n}"));
                    }
                }
                "max_len" => {
                    if let Some(AttrArg::Positional(e)) = attr.node.args.first()
                        && let Expr::Int(n) = e.node
                    {
                        schema_fields.push(format!("\"maxLength\": {n}"));
                    }
                }
                "email" => {
                    schema_fields.push("\"format\": \"email\"".to_string());
                }
                "range" => {
                    if let (Some(AttrArg::Positional(min_e)), Some(AttrArg::Positional(max_e))) =
                        (attr.node.args.first(), attr.node.args.get(1))
                        && let (Expr::Int(min_v), Expr::Int(max_v)) = (&min_e.node, &max_e.node)
                    {
                        schema_fields.push(format!("\"minimum\": {min_v}"));
                        schema_fields.push(format!("\"maximum\": {max_v}"));
                    }
                }
                _ => {}
            }
        }

        props.push(format!(
            "        {}: {{ {} }}",
            json_str(&f.node.name),
            schema_fields.join(", ")
        ));
    }

    format!(
        "    {}: {{\n      \"type\": \"object\",\n      \"properties\": {{\n{}\n      }},\n      \"required\": [{}]\n    }}",
        json_str(&s.name),
        props.join(",\n"),
        required.join(", ")
    )
}

fn emit_operation(
    tag: &str,
    method: &str,
    f: &FnDecl,
    struct_map: &BTreeMap<String, &StructDecl>,
) -> String {
    let mut sections = vec![
        format!("        \"operationId\": {}", json_str(&f.sig.name)),
        format!("        \"tags\": [{}]", json_str(tag)),
    ];

    let mut params = Vec::new();
    let mut request_body: Option<String> = None;
    let mut has_auth = f.sig.attrs.iter().any(|a| a.node.name == "require_role");
    let mut has_validation = false;

    for p in &f.sig.params {
        if let Param::Typed { pattern, ty } = &p.node {
            let head = type_head(&ty.node);
            if head == "AuthUser" {
                has_auth = true;
            } else if head == "Path" {
                let pname = pattern_inner_name(pattern).unwrap_or_else(|| "id".to_string());
                let inner_schema = match &ty.node {
                    TypeExpr::Named { generics, .. } if !generics.is_empty() => {
                        type_to_json_schema_parts(&generics[0].node).join(", ")
                    }
                    _ => "\"type\": \"string\"".to_string(),
                };
                params.push(format!(
                    "{{ \"name\": {}, \"in\": \"path\", \"required\": true, \"schema\": {{ {} }} }}",
                    json_str(&pname),
                    inner_schema
                ));
            } else if head == "Query" {
                if let TypeExpr::Named { generics, .. } = &ty.node
                    && let Some(q_ty) = generics.first()
                {
                    let q_name = type_head(&q_ty.node);
                    if let Some(q_struct) = struct_map.get(&q_name) {
                        for fld in &q_struct.fields {
                            let is_opt = type_head(&fld.node.ty.node) == "Option";
                            let schema_parts = type_to_json_schema_parts(&fld.node.ty.node).join(", ");
                            params.push(format!(
                                "{{ \"name\": {}, \"in\": \"query\", \"required\": {}, \"schema\": {{ {} }} }}",
                                json_str(&fld.node.name),
                                !is_opt,
                                schema_parts
                            ));
                        }
                    } else if q_name == "PageQuery" {
                        params.push("{ \"name\": \"page\", \"in\": \"query\", \"required\": false, \"schema\": { \"type\": \"integer\" } }".to_string());
                        params.push("{ \"name\": \"per_page\", \"in\": \"query\", \"required\": false, \"schema\": { \"type\": \"integer\" } }".to_string());
                    }
                }
            } else if head == "ValidatedJson" || head == "Validated" || head == "Json" {
                if head == "ValidatedJson" || head == "Validated" {
                    has_validation = true;
                }
                if let TypeExpr::Named { generics, .. } = &ty.node
                    && let Some(dto_ty) = generics.first()
                {
                    let dto_name = type_head(&dto_ty.node);
                    request_body = Some(format!(
                        "        \"requestBody\": {{\n          \"required\": true,\n          \"content\": {{ \"application/json\": {{ \"schema\": {{ \"$ref\": \"#/components/schemas/{dto_name}\" }} }} }}\n        }}"
                    ));
                }
            }
        }
    }

    if !params.is_empty() {
        sections.push(format!("        \"parameters\": [{}]", params.join(", ")));
    }
    if let Some(rb) = request_body {
        sections.push(rb);
    }
    if has_auth {
        sections.push("        \"security\": [{ \"bearerAuth\": [] }]".to_string());
    }

    let ok_status = match method {
        "post" => "201",
        "delete" => "204",
        _ => "200",
    };

    let mut responses = vec![format!(
        "          {}: {{ \"description\": \"Success\" }}",
        json_str(ok_status)
    )];
    if has_auth {
        responses.push("          \"401\": { \"description\": \"Unauthorized\", \"content\": { \"application/json\": { \"schema\": { \"$ref\": \"#/components/schemas/ApiError\" } } } }".to_string());
        responses.push("          \"403\": { \"description\": \"Forbidden\", \"content\": { \"application/json\": { \"schema\": { \"$ref\": \"#/components/schemas/ApiError\" } } } }".to_string());
    }
    if has_validation {
        responses.push("          \"422\": { \"description\": \"Validation Error\", \"content\": { \"application/json\": { \"schema\": { \"$ref\": \"#/components/schemas/ApiError\" } } } }".to_string());
    }
    responses.push("          \"500\": { \"description\": \"Internal Error\", \"content\": { \"application/json\": { \"schema\": { \"$ref\": \"#/components/schemas/ApiError\" } } } }".to_string());

    sections.push(format!(
        "        \"responses\": {{\n{}\n        }}",
        responses.join(",\n")
    ));

    format!("      {}: {{\n{}\n      }}", json_str(method), sections.join(",\n"))
}

fn type_to_json_schema_parts(ty: &TypeExpr) -> Vec<String> {
    match ty {
        TypeExpr::Named { path, generics } => match path.last().map(String::as_str) {
            Some("int" | "long" | "byte") => vec!["\"type\": \"integer\"".to_string()],
            Some("float" | "double" | "decimal" | "number") => {
                vec!["\"type\": \"number\"".to_string()]
            }
            Some("str" | "string") => vec!["\"type\": \"string\"".to_string()],
            Some("DateTime") => vec![
                "\"type\": \"string\"".to_string(),
                "\"format\": \"date-time\"".to_string(),
            ],
            Some("Guid" | "Uuid") => vec![
                "\"type\": \"string\"".to_string(),
                "\"format\": \"uuid\"".to_string(),
            ],
            Some("bool") => vec!["\"type\": \"boolean\"".to_string()],
            Some("Option") => generics
                .first()
                .map(|g| type_to_json_schema_parts(&g.node))
                .unwrap_or_else(|| vec!["\"type\": \"string\"".to_string()]),
            Some("list" | "List" | "Array") => {
                let item = generics
                    .first()
                    .map(|g| type_to_json_schema_parts(&g.node).join(", "))
                    .unwrap_or_else(|| "\"type\": \"string\"".to_string());
                vec![
                    "\"type\": \"array\"".to_string(),
                    format!("\"items\": {{ {item} }}"),
                ]
            }
            Some("Page") => {
                let item = generics
                    .first()
                    .map(|g| type_to_json_schema_parts(&g.node).join(", "))
                    .unwrap_or_else(|| "\"type\": \"object\"".to_string());
                vec![
                    "\"type\": \"object\"".to_string(),
                    format!(
                        "\"properties\": {{ \"items\": {{ \"type\": \"array\", \"items\": {{ {item} }} }}, \"total\": {{ \"type\": \"integer\" }}, \"page\": {{ \"type\": \"integer\" }}, \"per_page\": {{ \"type\": \"integer\" }}, \"total_pages\": {{ \"type\": \"integer\" }} }}"
                    ),
                ]
            }
            Some(other) => vec![format!("\"$ref\": \"#/components/schemas/{other}\"")],
            None => vec!["\"type\": \"object\"".to_string()],
        },
        _ => vec!["\"type\": \"object\"".to_string()],
    }
}

fn type_head(ty: &TypeExpr) -> String {
    match ty {
        TypeExpr::Named { path, .. } => path.last().cloned().unwrap_or_default(),
        _ => String::new(),
    }
}

fn pattern_inner_name(pat: &ParamPattern) -> Option<String> {
    match pat {
        ParamPattern::Ident { name, .. } => Some(name.clone()),
        ParamPattern::TupleStruct { inner, .. } => pattern_inner_name(inner),
    }
}

fn find_string_attr(attrs: &[crate::span::Spanned<Attribute>], name: &str) -> Option<String> {
    for attr in attrs {
        if attr.node.name == name
            && let Some(AttrArg::Positional(expr)) = attr.node.args.first()
            && let Expr::Str(s) = &expr.node
        {
            return Some(s.clone());
        }
    }
    None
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

fn json_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse_source;

    #[test]
    fn generates_openapi_31_from_tasks_api() {
        let src = include_str!("../../../examples/tasks_api/src/main.fr");
        let program = parse_source(src).unwrap();
        let json = generate_openapi_json(&program, "Tasks API", "0.1.0");

        assert!(json.contains("\"openapi\": \"3.1.0\""));
        assert!(json.contains("\"/api/v1/tasks\""));
        assert!(json.contains("\"/api/v1/tasks/{id}\""));
        assert!(json.contains("\"/api/v1/auth/login\""));
        assert!(json.contains("\"bearerAuth\""));
        assert!(json.contains("\"minLength\": 3"));
        assert!(json.contains("\"format\": \"email\""));
    }

    #[test]
    fn groups_vertical_slice_endpoints_by_resource_tag_and_supports_tag_attr() {
        let src = r#"
@group("/api/v1/notes")
mod create_note_route {
    @post("/")
    async fn create_note() -> Result[StatusCode, ApiError] {
        return Ok(StatusCode.CREATED)
    }
}

@group("/api/v1/notes")
mod list_notes_route {
    @get("/")
    async fn list_notes() -> Result[StatusCode, ApiError] {
        return Ok(StatusCode.OK)
    }
}

@group("/api/v1/auth")
@tag("Authentication")
mod auth_login_route {
    @post("/login")
    async fn login() -> Result[StatusCode, ApiError] {
        return Ok(StatusCode.OK)
    }
}
"#;
        let program = parse_source(src).unwrap();
        let json = generate_openapi_json(&program, "Notes API", "0.1.0");
        assert!(json.contains("\"tags\": [\"Notes\"]"));
        assert!(json.contains("\"tags\": [\"Authentication\"]"));
        assert!(!json.contains("create_note_route"));
        assert!(!json.contains("list_notes_route"));
    }

    #[test]
    fn emits_query_parameters_for_query_extractors() {
        let src = r#"
struct ErpPageQuery {
    page: Option[u64]
    pagesize: Option[u64]
    filter: Option[string]
    sucursal: Option[long]
}

@group("/api/v1/erp/productos")
mod productos_routes {
    @get("/")
    async fn list_productos(state: AppState, q: Query[ErpPageQuery]) -> ApiResult[Page[string]] {
        return ok(Page.new([], 0, 1, 20))
    }

    @get("/legacy")
    async fn list_legacy(state: AppState, q: Query[PageQuery]) -> ApiResult[Page[string]] {
        return ok(Page.new([], 0, 1, 20))
    }
}
"#;
        let program = parse_source(src).unwrap();
        let json = generate_openapi_json(&program, "ERP API", "0.1.8");
        assert!(json.contains("\"name\": \"page\", \"in\": \"query\""));
        assert!(json.contains("\"name\": \"pagesize\", \"in\": \"query\""));
        assert!(json.contains("\"name\": \"filter\", \"in\": \"query\""));
        assert!(json.contains("\"name\": \"sucursal\", \"in\": \"query\""));
        assert!(json.contains("\"name\": \"per_page\", \"in\": \"query\""));
    }
}

fn resolve_operation_tag(m: &ModDecl, group_prefix: &str, f: &FnDecl) -> String {
    if let Some(explicit) = find_string_attr(&f.sig.attrs, "tag") {
        return explicit;
    }
    if let Some(explicit) = find_string_attr(&m.attrs, "tag") {
        return explicit;
    }
    let meaningful = group_prefix
        .split('/')
        .map(str::trim)
        .filter(|seg| !seg.is_empty() && !seg.starts_with('{'))
        .filter(|seg| !seg.eq_ignore_ascii_case("api") && !is_version_segment(seg))
        .next_back();

    match meaningful {
        Some(seg) => seg
            .split(['-', '_'])
            .filter(|p| !p.is_empty())
            .map(|p| {
                let mut chars = p.chars();
                match chars.next() {
                    Some(first) => format!("{}{}", first.to_uppercase(), chars.as_str()),
                    None => String::new(),
                }
            })
            .collect::<String>(),
        None => m.name.clone(),
    }
}

fn is_version_segment(seg: &str) -> bool {
    let lower = seg.to_ascii_lowercase();
    lower.starts_with('v')
        && lower.len() >= 2
        && lower[1..].chars().all(|c| c.is_ascii_digit())
}
