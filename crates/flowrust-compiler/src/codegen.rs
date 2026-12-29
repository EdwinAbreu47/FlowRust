use std::collections::BTreeMap;

use crate::{
    CompileError,
    ast::*,
    span::Spanned,
};

/// Transpila un `Program` AST de FlowRust a código fuente Rust idiomático.
pub fn generate_rust(program: &Program) -> Result<String, CompileError> {
    generate_rust_with_config(program, &CodegenConfig::default())
}

/// Transpila un `Program` AST de FlowRust a código fuente Rust con opciones de backend.
pub fn generate_rust_with_config(
    program: &Program,
    codegen_cfg: &CodegenConfig,
) -> Result<String, CompileError> {
    let mut cg = Codegen::new();
    cg.mysql_mode = codegen_cfg.mysql_mode;
    cg.emit_program(program)?;
    Ok(cg.out)
}

/// Opciones declarativas de cableado para `AppState` y `main()` leídas desde `flowrust.toml`.
#[derive(Debug, Clone, Default)]
pub struct CodegenConfig {
    pub enable_jobs: bool,
    pub enable_redis_realtime: bool,
    pub mysql_mode: bool,
}

/// Genera un `main.rs` ejecutable completo a partir de un `Program` AST.
/// Si el programa no define `fn main`, genera `AppState` y `#[tokio::main] async fn main()`
/// conectando automáticamente los módulos con `@group(...)` y handlers del `Mediator`.
pub fn generate_executable_rust(program: &Program) -> Result<String, CompileError> {
    generate_executable_rust_with_config(program, &CodegenConfig::default())
}

/// Genera un `main.rs` ejecutable inyectando opcionalmente `DatabaseJobStore` y `RealtimeHub` en `AppState`.
pub fn generate_executable_rust_with_config(
    program: &Program,
    codegen_cfg: &CodegenConfig,
) -> Result<String, CompileError> {
    let mut body = generate_rust_with_config(program, codegen_cfg)?;

    let has_main = program
        .items
        .iter()
        .any(|item| matches!(&item.node, Item::Function(f) if f.sig.name == "main"));

    if !has_main {
        let mut grouped_routes: BTreeMap<String, Vec<(&'static str, String)>> = BTreeMap::new();
        let mut entity_mods: Vec<String> = Vec::new();
        let mut command_handlers: Vec<(String, bool)> = Vec::new();
        let mut query_handlers: Vec<(String, bool)> = Vec::new();
        let mut cron_tasks: Vec<(String, String, bool)> = Vec::new();
        let mut seeder_tasks: Vec<(String, bool, bool)> = Vec::new();

        // Detectar si los handlers tienen campo `db`
        let mut struct_has_db: BTreeMap<String, bool> = BTreeMap::new();
        for item in &program.items {
            if let Item::Struct(s) = &item.node {
                let has_db = s.fields.iter().any(|f| f.node.name == "db");
                struct_has_db.insert(s.name.clone(), has_db);
            }
        }

        for item in &program.items {
            match &item.node {
                Item::Entity(e) => {
                    entity_mods.push(to_snake_case(&e.name));
                }
                Item::Function(f) => {
                    if let Some(expr) = find_string_attr(&f.sig.attrs, "cron") {
                        cron_tasks.push((f.sig.name.clone(), expr, !f.sig.params.is_empty()));
                    }
                    if has_attr(&f.sig.attrs, "seeder") || f.sig.name == "seed" {
                        seeder_tasks.push((f.sig.name.clone(), !f.sig.params.is_empty(), f.sig.is_async));
                    }
                }
                Item::Mod(m) => {
                    for sub in &m.items {
                        if let Item::Function(f) = &sub.node {
                            if let Some(expr) = find_string_attr(&f.sig.attrs, "cron") {
                                cron_tasks.push((
                                    format!("{}::{}", m.name, f.sig.name),
                                    expr,
                                    !f.sig.params.is_empty(),
                                ));
                            }
                            if has_attr(&f.sig.attrs, "seeder") {
                                seeder_tasks.push((
                                    format!("{}::{}", m.name, f.sig.name),
                                    !f.sig.params.is_empty(),
                                    f.sig.is_async,
                                ));
                            }
                        }
                    }
                    if let Some(prefix) = find_string_attr(&m.attrs, "group") {
                        for sub in &m.items {
                            if let Item::Function(f) = &sub.node {
                                for &(attr_name, axum_fn) in &[
                                    ("get", "get"),
                                    ("post", "post"),
                                    ("patch", "patch"),
                                    ("delete", "delete"),
                                ] {
                                    if let Some(sub_path) = find_string_attr(&f.sig.attrs, attr_name) {
                                        let full_path = join_paths(&prefix, &sub_path);
                                        grouped_routes
                                            .entry(full_path)
                                            .or_default()
                                            .push((axum_fn, format!("{}::{}", m.name, f.sig.name)));
                                    }
                                }
                            }
                        }
                    }
                }
                Item::Impl(imp) => {
                    if let Some(trait_ref) = &imp.trait_ref {
                        let trait_name = type_head_name(&trait_ref.node);
                        let target_name = type_head_name(&imp.target.node);
                        let has_db = struct_has_db.get(&target_name).copied().unwrap_or(false);
                        if trait_name == "CommandHandler" {
                            command_handlers.push((target_name, has_db));
                        } else if trait_name == "QueryHandler" {
                            query_handlers.push((target_name, has_db));
                        }
                    }
                }
                _ => {}
            }
        }

        body.push_str("\n#[derive(Clone)]\npub struct AppState {\n");
        body.push_str("    pub db: Arc<DatabaseConnection>,\n");
        body.push_str("    pub mediator: Arc<Mediator>,\n");
        body.push_str("    pub jwt: JwtConfig,\n");
        if codegen_cfg.enable_jobs {
            body.push_str("    pub jobs: DatabaseJobStore,\n");
        }
        if codegen_cfg.enable_redis_realtime {
            body.push_str("    pub realtime: RealtimeHub,\n");
        }
        body.push_str("}\n\n");
        body.push_str("impl AsRef<JwtConfig> for AppState {\n");
        body.push_str("    fn as_ref(&self) -> &JwtConfig { &self.jwt }\n");
        body.push_str("}\n\n");

        body.push_str("\npub async fn migrate_entities(db: &DatabaseConnection) -> Result<(), sea_orm::DbErr> {\n");
        body.push_str("    let backend = db.get_database_backend();\n");
        body.push_str("    let schema = sea_orm::Schema::new(backend);\n");
        for em in &entity_mods {
            body.push_str(&format!(
                "    let mut stmt_{em} = schema.create_table_from_entity({em}::Entity);\n"
            ));
            body.push_str(&format!("    stmt_{em}.if_not_exists();\n"));
            body.push_str(&format!("    db.execute(backend.build(&stmt_{em})).await?;\n"));
        }
        body.push_str("    Ok(())\n");
        body.push_str("}\n\n");

        body.push_str("#[tokio::main]\nasync fn main() -> Result<(), Box<dyn std::error::Error>> {\n");
        body.push_str("    let cfg = AppConfig::from_env_or_dev();\n");
        body.push_str("    let mut db_opts = sea_orm::ConnectOptions::new(&cfg.database_url);\n");
        body.push_str("    if cfg.database_url == \"sqlite::memory:\" {\n");
        body.push_str("        db_opts.max_connections(1);\n");
        body.push_str("    }\n");
        body.push_str("    let db = Arc::new(Database::connect(db_opts).await?);\n");
        body.push_str("    migrate_entities(&db).await?;\n");
        body.push_str("    let mut mediator = Mediator::new();\n");

        for (handler, has_db) in &command_handlers {
            if *has_db {
                body.push_str(&format!(
                    "    mediator.register_command({handler} {{ db: Arc::clone(&db) }});\n"
                ));
            } else {
                body.push_str(&format!("    mediator.register_command({handler});\n"));
            }
        }
        for (handler, has_db) in &query_handlers {
            if *has_db {
                body.push_str(&format!(
                    "    mediator.register_query({handler} {{ db: Arc::clone(&db) }});\n"
                ));
            } else {
                body.push_str(&format!("    mediator.register_query({handler});\n"));
            }
        }

        let mut state_fields = String::from(
            "db: Arc::clone(&db), mediator: Arc::new(mediator), jwt: JwtConfig::new(cfg.jwt_secret.clone(), cfg.jwt_ttl_seconds)",
        );
        if codegen_cfg.enable_jobs {
            body.push_str("    let jobs = DatabaseJobStore::new(Arc::clone(&db));\n");
            body.push_str("    jobs.ensure_table().await?;\n");
            state_fields.push_str(", jobs");
        }
        if codegen_cfg.enable_redis_realtime {
            body.push_str("    let realtime = if let Some(ref r_url) = cfg.redis_url {\n");
            body.push_str("        RealtimeHub::with_backend(Arc::new(RedisRealtimeBackend::connect(r_url, &cfg.realtime_channel, 64)?))\n");
            body.push_str("    } else {\n");
            body.push_str("        RealtimeHub::new(64)\n");
            body.push_str("    };\n");
            state_fields.push_str(", realtime");
        }
        body.push_str(&format!("    let state = AppState {{ {state_fields} }};\n"));
        body.push_str("    if std::env::args().any(|a| a == \"--seed\") {\n");
        if seeder_tasks.is_empty() {
            body.push_str("        println!(\"No se encontraron funciones @seeder en el proyecto.\");\n");
        } else {
            for (fn_path, takes_state, is_async) in &seeder_tasks {
                let arg = if *takes_state { "state.clone()" } else { "" };
                let await_suffix = if *is_async { ".await" } else { "" };
                body.push_str(&format!("        let _ = {fn_path}({arg}){await_suffix};\n"));
                body.push_str(&format!("        println!(\"Seeder ejecutado: {fn_path}\");\n"));
            }
        }
        body.push_str("        return Ok(());\n");
        body.push_str("    }\n");
        for (fn_path, cron_expr, takes_state) in &cron_tasks {
            if *takes_state {
                body.push_str(&format!(
                    "    {{\n        let cron_state = state.clone();\n        flowrust_runtime::cron::spawn_cron_task({fn_path:?}, {cron_expr:?}, move || {{\n            let st = cron_state.clone();\n            async move {{ let _ = {fn_path}(st).await; }}\n        }});\n    }}\n"
                ));
            } else {
                body.push_str(&format!(
                    "    flowrust_runtime::cron::spawn_cron_task({fn_path:?}, {cron_expr:?}, || async move {{ let _ = {fn_path}().await; }});\n"
                ));
            }
        }
        body.push_str("    let limiter = RateLimiter::new(cfg.rate_limit_max, cfg.rate_limit_window_secs);\n");
        let openapi_json = crate::openapi::generate_openapi_json(program, "FlowRust API", "0.1.0");
        body.push_str(&format!(
            "\npub const OPENAPI_SPEC_JSON: &str = {openapi_json:?};\n"
        ));

        body.push_str("    let app = Router::new()\n");
        for (full_path, handlers) in &grouped_routes {
            let chain = handlers
                .iter()
                .enumerate()
                .map(|(idx, (method, fn_path))| {
                    if idx == 0 {
                        format!("{method}({fn_path})")
                    } else {
                        format!(".{method}({fn_path})")
                    }
                })
                .collect::<String>();
            body.push_str(&format!("        .route({full_path:?}, {chain})\n"));
        }
        body.push_str("        .merge(health_router(Arc::clone(&db)))\n");
        body.push_str("        .merge(openapi_router(OPENAPI_SPEC_JSON))\n");
        body.push_str("        .layer(build_cors_layer(&cfg.cors_origins))\n");
        body.push_str("        .layer(axum::middleware::from_fn_with_state(limiter, rate_limit_middleware))\n");
        body.push_str("        .layer(axum::middleware::from_fn(request_logging_middleware))\n");
        body.push_str("        .layer(PropagateRequestIdLayer::x_request_id())\n");
        body.push_str("        .layer(SetRequestIdLayer::x_request_id(MakeRequestUuid))\n");
        body.push_str("        .with_state(state);\n");
        body.push_str("    let listener = tokio::net::TcpListener::bind(&cfg.server_addr).await?;\n");
        body.push_str("    println!(\"FlowRust app escuchando en http://{}\", cfg.server_addr);\n");
        body.push_str("    axum::serve(listener, app).await?;\n");
        body.push_str("    Ok(())\n");
        body.push_str("}\n");
    }

    Ok(body)
}

struct Codegen {
    out: String,
    indent: usize,
    declarative_validators: BTreeMap<String, Vec<String>>,
    manual_validators: std::collections::HashSet<String>,
    struct_string_fields: BTreeMap<String, std::collections::HashSet<String>>,
    struct_string_list_fields: BTreeMap<String, std::collections::HashSet<String>>,
    fn_string_list_params: BTreeMap<String, Vec<bool>>,
    fn_ref_params: BTreeMap<String, Vec<bool>>,
    entity_relation_methods: std::collections::HashSet<String>,
    current_fn_returns_str: bool,
    current_fn_returns_str_list: bool,
    mysql_mode: bool,
}

impl Codegen {
    fn new() -> Self {
        let mut fn_string_list_params = BTreeMap::new();
        fn_string_list_params.insert("issue_token".to_string(), vec![false, false, true]);
        let mut fn_ref_params = BTreeMap::new();
        fn_ref_params.insert("hash_password".to_string(), vec![true]);
        fn_ref_params.insert("verify_password".to_string(), vec![true, true]);
        fn_ref_params.insert("issue_token".to_string(), vec![true, false, false]);
        fn_ref_params.insert("verify_token".to_string(), vec![true, true]);
        Self {
            out: String::new(),
            indent: 0,
            declarative_validators: BTreeMap::new(),
            manual_validators: std::collections::HashSet::new(),
            struct_string_fields: BTreeMap::new(),
            struct_string_list_fields: BTreeMap::new(),
            fn_string_list_params,
            fn_ref_params,
            entity_relation_methods: std::collections::HashSet::new(),
            current_fn_returns_str: false,
            current_fn_returns_str_list: false,
            mysql_mode: false,
        }
    }

    fn push_indent(&mut self) {
        for _ in 0..self.indent {
            self.out.push_str("    ");
        }
    }

    fn line(&mut self, s: &str) {
        self.push_indent();
        self.out.push_str(s);
        self.out.push('\n');
    }

    fn emit_program(&mut self, program: &Program) -> Result<(), CompileError> {
        for item in &program.items {
            match &item.node {
                Item::Struct(s) => {
                    let checks = collect_declarative_checks(s)?;
                    if !checks.is_empty() {
                        self.declarative_validators.insert(s.name.clone(), checks);
                    }
                    let str_fields = s
                        .fields
                        .iter()
                        .filter(|f| self.emit_type(&f.node.ty.node) == "String")
                        .map(|f| f.node.name.clone())
                        .collect::<std::collections::HashSet<_>>();
                    if !str_fields.is_empty() {
                        self.struct_string_fields.insert(s.name.clone(), str_fields);
                    }
                    let str_list_fields = s
                        .fields
                        .iter()
                        .filter(|f| self.emit_type(&f.node.ty.node) == "Vec<String>")
                        .map(|f| f.node.name.clone())
                        .collect::<std::collections::HashSet<_>>();
                    if !str_list_fields.is_empty() {
                        self.struct_string_list_fields.insert(s.name.clone(), str_list_fields);
                    }
                }
                Item::Function(f) => {
                    self.record_fn_string_list_params(f);
                    self.record_fn_ref_params(f);
                }
                Item::Mod(m) => {
                    for sub in &m.items {
                        if let Item::Function(f) = &sub.node {
                            self.record_fn_string_list_params(f);
                            self.record_fn_ref_params(f);
                        }
                    }
                }
                Item::Impl(imp) if imp.trait_ref.is_none() => {
                    if imp.items.iter().any(|it| {
                        matches!(&it.node, ImplItem::Function(f) if f.sig.name == "validate" || f.sig.name == "validar")
                    }) {
                        self.manual_validators.insert(type_head_name(&imp.target.node));
                    }
                }
                Item::Validator(v) => {
                    self.manual_validators.insert(v.target.clone());
                }
                _ => {}
            }
        }

        self.line("#![allow(unused_imports, dead_code)]");
        self.line("use std::collections::HashMap;");
        self.line("use std::sync::Arc;");
        self.line("use axum::{Json, Router, extract::{Path, State}, http::StatusCode, routing::{delete, get, patch, post}};");
        self.line("use flowrust_runtime::prelude::*;");
        self.line("use sea_orm::{ActiveModelTrait, ColumnTrait, ConnectionTrait, Database, DatabaseConnection, EntityTrait, QueryFilter, Set};");
        self.line("use serde::{Deserialize, Serialize};");

        let mut seen_uses = std::collections::BTreeSet::new();
        for item in &program.items {
            if let Item::Use(path) = &item.node
                && seen_uses.insert(path.clone())
            {
                self.line(&format!("use {path};"));
            }
        }
        self.out.push('\n');

        if self.mysql_mode {
            self.line("fn __flowrust_mysql_get_i64(row: &sea_orm::QueryResult, pre: &str, col: &str) -> Result<i64, sea_orm::DbErr> {");
            self.line("    if let Ok(v) = row.try_get::<i64>(pre, col) { return Ok(v); }");
            self.line("    if let Ok(v) = row.try_get::<i32>(pre, col) { return Ok(v as i64); }");
            self.line("    if let Ok(v) = row.try_get::<u32>(pre, col) { return Ok(v as i64); }");
            self.line("    if let Ok(v) = row.try_get::<u64>(pre, col) { return Ok(v as i64); }");
            self.line("    if let Ok(v) = row.try_get::<i16>(pre, col) { return Ok(v as i64); }");
            self.line("    if let Ok(v) = row.try_get::<u16>(pre, col) { return Ok(v as i64); }");
            self.line("    row.try_get::<i64>(pre, col)");
            self.line("}");
            self.line("fn __flowrust_mysql_get_opt_i64(row: &sea_orm::QueryResult, pre: &str, col: &str) -> Result<Option<i64>, sea_orm::DbErr> {");
            self.line("    if let Ok(v) = row.try_get::<Option<i64>>(pre, col) { return Ok(v); }");
            self.line("    if let Ok(v) = row.try_get::<Option<i32>>(pre, col) { return Ok(v.map(|x| x as i64)); }");
            self.line("    if let Ok(v) = row.try_get::<Option<u32>>(pre, col) { return Ok(v.map(|x| x as i64)); }");
            self.line("    if let Ok(v) = row.try_get::<Option<u64>>(pre, col) { return Ok(v.map(|x| x as i64)); }");
            self.line("    if let Ok(v) = row.try_get::<Option<i16>>(pre, col) { return Ok(v.map(|x| x as i64)); }");
            self.line("    if let Ok(v) = row.try_get::<Option<u16>>(pre, col) { return Ok(v.map(|x| x as i64)); }");
            self.line("    row.try_get::<Option<i64>>(pre, col)");
            self.line("}");
            self.line("fn __flowrust_mysql_get_f64(row: &sea_orm::QueryResult, pre: &str, col: &str) -> Result<f64, sea_orm::DbErr> {");
            self.line("    if let Ok(v) = row.try_get::<f64>(pre, col) { return Ok(v); }");
            self.line("    if let Ok(v) = row.try_get::<sea_orm::prelude::Decimal>(pre, col) { return Ok(v.to_string().parse::<f64>().unwrap_or(0.0)); }");
            self.line("    if let Ok(v) = row.try_get::<f32>(pre, col) { return Ok(v as f64); }");
            self.line("    row.try_get::<f64>(pre, col)");
            self.line("}");
            self.line("fn __flowrust_mysql_get_opt_f64(row: &sea_orm::QueryResult, pre: &str, col: &str) -> Result<Option<f64>, sea_orm::DbErr> {");
            self.line("    if let Ok(v) = row.try_get::<Option<f64>>(pre, col) { return Ok(v); }");
            self.line("    if let Ok(v) = row.try_get::<Option<sea_orm::prelude::Decimal>>(pre, col) { return Ok(v.map(|d| d.to_string().parse::<f64>().unwrap_or(0.0))); }");
            self.line("    if let Ok(v) = row.try_get::<Option<f32>>(pre, col) { return Ok(v.map(|x| x as f64)); }");
            self.line("    row.try_get::<Option<f64>>(pre, col)");
            self.line("}");
            self.line("fn __flowrust_mysql_get_string(row: &sea_orm::QueryResult, pre: &str, col: &str) -> Result<String, sea_orm::DbErr> {");
            self.line("    if let Ok(v) = row.try_get::<String>(pre, col) { return Ok(v); }");
            self.line("    if let Ok(v) = row.try_get::<sea_orm::prelude::Date>(pre, col) { return Ok(v.to_string()); }");
            self.line("    if let Ok(v) = row.try_get::<sea_orm::prelude::DateTime>(pre, col) { return Ok(v.to_string()); }");
            self.line("    if let Ok(v) = row.try_get::<sea_orm::prelude::Json>(pre, col) { return Ok(v.to_string()); }");
            self.line("    if let Ok(v) = row.try_get::<sea_orm::prelude::DateTimeUtc>(pre, col) { return Ok(v.to_string()); }");
            self.line("    if let Ok(v) = row.try_get::<sea_orm::prelude::Uuid>(pre, col) { return Ok(v.to_string()); }");
            self.line("    row.try_get::<String>(pre, col)");
            self.line("}");
            self.line("fn __flowrust_mysql_get_opt_string(row: &sea_orm::QueryResult, pre: &str, col: &str) -> Result<Option<String>, sea_orm::DbErr> {");
            self.line("    if let Ok(v) = row.try_get::<Option<String>>(pre, col) { return Ok(v); }");
            self.line("    if let Ok(v) = row.try_get::<Option<sea_orm::prelude::Date>>(pre, col) { return Ok(v.map(|x| x.to_string())); }");
            self.line("    if let Ok(v) = row.try_get::<Option<sea_orm::prelude::DateTime>>(pre, col) { return Ok(v.map(|x| x.to_string())); }");
            self.line("    if let Ok(v) = row.try_get::<Option<sea_orm::prelude::Json>>(pre, col) { return Ok(v.map(|x| x.to_string())); }");
            self.line("    if let Ok(v) = row.try_get::<Option<sea_orm::prelude::DateTimeUtc>>(pre, col) { return Ok(v.map(|x| x.to_string())); }");
            self.line("    if let Ok(v) = row.try_get::<Option<sea_orm::prelude::Uuid>>(pre, col) { return Ok(v.map(|x| x.to_string())); }");
            self.line("    row.try_get::<Option<String>>(pre, col)");
            self.line("}");
            self.out.push('\n');
        }

        for item in &program.items {
            if !matches!(&item.node, Item::Test(_) | Item::Use(_)) {
                self.emit_item(&item.node)?;
                self.out.push('\n');
            }
        }

        let tests: Vec<&TestDecl> = program
            .items
            .iter()
            .filter_map(|it| match &it.node {
                Item::Test(t) => Some(t),
                _ => None,
            })
            .collect();

        if !tests.is_empty() {
            self.line("#[cfg(test)]");
            self.line("mod flowrust_tests {");
            self.indent += 1;
            self.line("use super::*;");
            self.out.push('\n');
            for (idx, t) in tests.iter().enumerate() {
                let fn_name = sanitize_test_name(&t.name, idx);
                self.line("#[tokio::test]");
                self.line(&format!("async fn {fn_name}() {{"));
                self.indent += 1;
                for stmt in &t.body {
                    self.emit_stmt(&stmt.node)?;
                }
                self.indent -= 1;
                self.line("}");
                self.out.push('\n');
            }
            self.indent -= 1;
            self.line("}");
        }
        Ok(())
    }

    fn emit_item(&mut self, item: &Item) -> Result<(), CompileError> {
        match item {
            Item::Import(_) | Item::Use(_) | Item::Test(_) => Ok(()),
            Item::Entity(e) => self.emit_entity(e),
            Item::Struct(s) => self.emit_struct(s),
            Item::TypeAlias { name, generics, ty } => {
                let g = format_generic_params(generics);
                let rust_ty = self.emit_type(&ty.node);
                self.line(&format!("pub type {name}{g} = {rust_ty};"));
                Ok(())
            }
            Item::Enum(e) => self.emit_enum(e),
            Item::Interface(i) => self.emit_interface(i),
            Item::Impl(imp) => self.emit_impl(imp),
            Item::Mod(m) => self.emit_mod(m),
            Item::Function(f) => self.emit_function(f, false),
            Item::Validator(v) => self.emit_validator(v),
        }
    }

    fn emit_validator(&mut self, v: &ValidatorDecl) -> Result<(), CompileError> {
        self.line(&format!("pub struct {};", v.name));
        self.out.push('\n');
        self.line(&format!("impl {} {{", v.name));
        self.indent += 1;
        self.line(&format!(
            "pub fn validate(model: &{}) -> Result<(), ApiError> {{",
            v.target
        ));
        self.indent += 1;
        self.line("model.validate()");
        self.indent -= 1;
        self.line("}");
        self.indent -= 1;
        self.line("}");
        self.out.push('\n');

        self.line(&format!("impl Validatable for {} {{", v.target));
        self.indent += 1;
        self.line("fn validate(&self) -> Result<(), ApiError> {");
        self.indent += 1;
        self.line("let mut __validator = FluentValidator::new();");
        self.emit_validator_rules(&v.rules)?;
        self.line("__validator.finish()");
        self.indent -= 1;
        self.line("}");
        self.indent -= 1;
        self.line("}");
        Ok(())
    }

    fn emit_validator_rules(&mut self, rules: &[Spanned<ValidatorRule>]) -> Result<(), CompileError> {
        for rule in rules {
            match &rule.node {
                ValidatorRule::RuleFor { field, chain } => {
                    let expr_str = self.emit_validator_chain(&chain.node, field)?;
                    self.line(&format!("{expr_str};"));
                }
                ValidatorRule::When { condition, rules: nested } => {
                    let cond = self.emit_expr(&condition.node)?;
                    self.line(&format!("if {cond} {{"));
                    self.indent += 1;
                    self.emit_validator_rules(nested)?;
                    self.indent -= 1;
                    self.line("}");
                }
                ValidatorRule::Unless { condition, rules: nested } => {
                    let cond = self.emit_expr(&condition.node)?;
                    self.line(&format!("if !({cond}) {{"));
                    self.indent += 1;
                    self.emit_validator_rules(nested)?;
                    self.indent -= 1;
                    self.line("}");
                }
            }
        }
        Ok(())
    }

    fn emit_validator_chain(&self, expr: &Expr, field: &str) -> Result<String, CompileError> {
        match expr {
            Expr::MethodCall {
                receiver,
                method,
                args,
            } => {
                let recv = self.emit_validator_chain(&receiver.node, field)?;
                let mut rendered_args = Vec::with_capacity(args.len());
                for a in args {
                    rendered_args.push(self.emit_expr(&a.node)?);
                }
                Ok(format!("{recv}.{method}({})", rendered_args.join(", ")))
            }
            Expr::Call { callee, args }
                if matches!(&callee.node, Expr::Ident(name) if name == "rule_for")
                    && args.len() == 1 =>
            {
                Ok(format!("__validator.rule_for(\"{field}\", &self.{field})"))
            }
            _ => self.emit_expr(expr),
        }
    }

    fn emit_enum(&mut self, e: &EnumDecl) -> Result<(), CompileError> {
        self.line("#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]");
        self.line(&format!("pub enum {} {{", e.name));
        self.indent += 1;
        for v in &e.variants {
            match v {
                EnumVariant::Unit(name) => self.line(&format!("{name},")),
                EnumVariant::Tuple { name, types } => {
                    let ts = types
                        .iter()
                        .map(|t| self.emit_type(&t.node))
                        .collect::<Vec<_>>()
                        .join(", ");
                    self.line(&format!("{name}({ts}),"));
                }
                EnumVariant::Struct { name, fields } => {
                    let fs = fields
                        .iter()
                        .map(|f| format!("{}: {}", f.node.name, self.emit_type(&f.node.ty.node)))
                        .collect::<Vec<_>>()
                        .join(", ");
                    self.line(&format!("{name} {{ {fs} }},"));
                }
            }
        }
        self.indent -= 1;
        self.line("}");
        Ok(())
    }

    fn emit_entity(&mut self, entity: &EntityDecl) -> Result<(), CompileError> {
        let mod_name = to_snake_case(&entity.name);
        let table_name = find_string_attr(&entity.attrs, "table").unwrap_or_else(|| mod_name.clone());

        let mut columns = Vec::new();
        let mut relations = Vec::new();

        for field in &entity.fields {
            if let Some(target_entity) = find_named_string_attr(&field.node.attrs, "has_many", "entity")
                .or_else(|| find_string_attr(&field.node.attrs, "has_many"))
            {
                self.entity_relation_methods
                    .insert(format!("find_with_{}", field.node.name));
                self.entity_relation_methods.insert(field.node.name.clone());
                relations.push(EntityRel::HasMany {
                    field_name: field.node.name.clone(),
                    variant: to_pascal_case(&field.node.name),
                    target_mod: to_snake_case(&target_entity),
                });
            } else if has_attr(&field.node.attrs, "belongs_to") {
                let target_entity = find_named_string_attr(&field.node.attrs, "belongs_to", "entity")
                    .ok_or_else(|| CompileError::CodegenError {
                        message: format!(
                            "@belongs_to en '{}.{}' requiere 'entity = \"...\"'",
                            entity.name, field.node.name
                        ),
                    })?;
                let from_col = find_named_string_attr(&field.node.attrs, "belongs_to", "from")
                    .ok_or_else(|| CompileError::CodegenError {
                        message: format!(
                            "@belongs_to en '{}.{}' requiere 'from = \"...\"'",
                            entity.name, field.node.name
                        ),
                    })?;
                let to_col = find_named_string_attr(&field.node.attrs, "belongs_to", "to")
                    .ok_or_else(|| CompileError::CodegenError {
                        message: format!(
                            "@belongs_to en '{}.{}' requiere 'to = \"...\"'",
                            entity.name, field.node.name
                        ),
                    })?;
                self.entity_relation_methods
                    .insert(format!("find_with_{}", field.node.name));
                self.entity_relation_methods.insert(field.node.name.clone());
                relations.push(EntityRel::BelongsTo {
                    field_name: field.node.name.clone(),
                    variant: to_pascal_case(&field.node.name),
                    target_mod: to_snake_case(&target_entity),
                    from_col: to_pascal_case(&from_col),
                    to_col: to_pascal_case(&to_col),
                });
            } else {
                columns.push(field);
            }
        }

        self.line(&format!("pub mod {mod_name} {{"));
        self.indent += 1;
        self.line("use sea_orm::entity::prelude::*;");
        self.line("use serde::{Deserialize, Serialize};");
        self.line("use flowrust_runtime::prelude::{DateTime, Utc};");
        let has_float = columns
            .iter()
            .any(|c| self.emit_type(&c.node.ty.node).contains("f64"));
        self.out.push('\n');
        if self.mysql_mode {
            self.line("#[derive(Copy, Clone, Default, Debug, DeriveEntity)]");
            self.line(&format!("#[sea_orm(table_name = {table_name:?})]"));
            self.line("pub struct Entity;");
            self.out.push('\n');

            self.line("#[derive(Copy, Clone, Debug, EnumIter, DeriveColumn)]");
            self.line("pub enum Column {");
            self.indent += 1;
            for field in &columns {
                let variant = to_pascal_case(&field.node.name);
                let col_name = &field.node.name;
                self.line(&format!("#[sea_orm(column_name = {col_name:?})]"));
                self.line(&format!("{variant},"));
            }
            self.indent -= 1;
            self.line("}");
            self.out.push('\n');

            self.line("impl sea_orm::prelude::ColumnTrait for Column {");
            self.indent += 1;
            self.line("type EntityName = Entity;");
            self.line("fn def(&self) -> sea_orm::prelude::ColumnDef {");
            self.indent += 1;
            self.line("match self {");
            self.indent += 1;
            for field in &columns {
                let variant = to_pascal_case(&field.node.name);
                let ty = self.emit_type(&field.node.ty.node);
                let is_opt = ty.starts_with("Option<") && ty.ends_with('>');
                let inner_ty = if is_opt {
                    &ty["Option<".len()..ty.len() - 1]
                } else {
                    ty.as_str()
                };
                let col_type = match inner_ty {
                    "i64" => "ColumnType::BigInteger",
                    "i32" => "ColumnType::Integer",
                    "u32" => "ColumnType::Unsigned",
                    "u64" => "ColumnType::BigUnsigned",
                    "u16" => "ColumnType::SmallUnsigned",
                    "u8" => "ColumnType::TinyUnsigned",
                    "f64" => "ColumnType::Double",
                    "bool" => "ColumnType::Boolean",
                    "DateTime<Utc>" => "ColumnType::TimestampWithTimeZone",
                    "Uuid" => "ColumnType::Uuid",
                    _ => "ColumnType::Text",
                };
                let mut expr = format!("{col_type}.def()");
                if is_opt || has_attr(&field.node.attrs, "nullable") {
                    expr.push_str(".nullable()");
                }
                if has_attr(&field.node.attrs, "unique") {
                    expr.push_str(".unique()");
                }
                if let Some(def) = find_string_attr(&field.node.attrs, "default") {
                    expr.push_str(&format!(".default_value({def:?})"));
                }
                self.line(&format!("Self::{variant} => {expr},"));
            }
            self.indent -= 1;
            self.line("}");
            self.indent -= 1;
            self.line("}");
            self.indent -= 1;
            self.line("}");
            self.out.push('\n');

            let mut pk_fields = Vec::new();
            let mut pk_auto_inc = true;
            for field in &columns {
                if let Some(pk_attr) = find_attr(&field.node.attrs, "primary_key") {
                    pk_fields.push(field);
                    if find_named_bool_arg(pk_attr, "auto_increment") == Some(false) {
                        pk_auto_inc = false;
                    }
                }
            }
            let pk_auto_inc = pk_auto_inc && pk_fields.len() == 1;
            self.line("#[derive(Copy, Clone, Debug, EnumIter, DerivePrimaryKey)]");
            self.line("pub enum PrimaryKey {");
            self.indent += 1;
            for pkf in &pk_fields {
                self.line(&format!("{},", to_pascal_case(&pkf.node.name)));
            }
            self.indent -= 1;
            self.line("}");
            let pk_ty = if pk_fields.len() == 1 {
                self.emit_type(&pk_fields[0].node.ty.node)
            } else {
                let parts: Vec<String> = pk_fields
                    .iter()
                    .map(|f| self.emit_type(&f.node.ty.node))
                    .collect();
                format!("({})", parts.join(", "))
            };
            self.line("impl PrimaryKeyTrait for PrimaryKey {");
            self.indent += 1;
            self.line(&format!("type ValueType = {pk_ty};"));
            self.line(&format!("fn auto_increment() -> bool {{ {pk_auto_inc} }}"));
            self.indent -= 1;
            self.line("}");
            self.out.push('\n');

            if has_float {
                self.line("#[derive(Clone, Debug, PartialEq, DeriveActiveModel, Serialize, Deserialize)]");
            } else {
                self.line("#[derive(Clone, Debug, PartialEq, Eq, DeriveActiveModel, Serialize, Deserialize)]");
            }
            self.line("pub struct Model {");
            self.indent += 1;
            for field in &columns {
                let ty = self.emit_type(&field.node.ty.node);
                self.line(&format!("pub {}: {ty},", field.node.name));
            }
            self.indent -= 1;
            self.line("}");
            self.out.push('\n');

            self.line("impl sea_orm::ModelTrait for Model {");
            self.indent += 1;
            self.line("type Entity = Entity;");
            self.line("fn get(&self, c: Column) -> sea_orm::Value {");
            self.indent += 1;
            self.line("match c {");
            self.indent += 1;
            for field in &columns {
                let variant = to_pascal_case(&field.node.name);
                let fname = &field.node.name;
                self.line(&format!("Column::{variant} => self.{fname}.clone().into(),"));
            }
            self.indent -= 1;
            self.line("}");
            self.indent -= 1;
            self.line("}");
            self.line("fn set(&mut self, c: Column, v: sea_orm::Value) {");
            self.indent += 1;
            self.line("match c {");
            self.indent += 1;
            for field in &columns {
                let variant = to_pascal_case(&field.node.name);
                let fname = &field.node.name;
                self.line(&format!("Column::{variant} => self.{fname} = v.unwrap(),"));
            }
            self.indent -= 1;
            self.line("}");
            self.indent -= 1;
            self.line("}");
            self.indent -= 1;
            self.line("}");
            self.out.push('\n');

            self.line("impl sea_orm::FromQueryResult for Model {");
            self.indent += 1;
            self.line("fn from_query_result(row: &sea_orm::QueryResult, pre: &str) -> std::result::Result<Self, sea_orm::DbErr> {");
            self.indent += 1;
            self.line("Ok(Self {");
            self.indent += 1;
            for field in &columns {
                let fname = &field.node.name;
                let ty = self.emit_type(&field.node.ty.node);
                let getter = match ty.as_str() {
                    "i64" => format!("super::__flowrust_mysql_get_i64(row, pre, {fname:?})?"),
                    "Option<i64>" => format!("super::__flowrust_mysql_get_opt_i64(row, pre, {fname:?})?"),
                    "f64" => format!("super::__flowrust_mysql_get_f64(row, pre, {fname:?})?"),
                    "Option<f64>" => format!("super::__flowrust_mysql_get_opt_f64(row, pre, {fname:?})?"),
                    "String" => format!("super::__flowrust_mysql_get_string(row, pre, {fname:?})?"),
                    "Option<String>" => format!("super::__flowrust_mysql_get_opt_string(row, pre, {fname:?})?"),
                    _ => format!("row.try_get(pre, {fname:?})?"),
                };
                self.line(&format!("{fname}: {getter},"));
            }
            self.indent -= 1;
            self.line("})");
            self.indent -= 1;
            self.line("}");
            self.indent -= 1;
            self.line("}");
        } else {
            if has_float {
                self.line("#[derive(Clone, Debug, PartialEq, DeriveEntityModel, Serialize, Deserialize)]");
            } else {
                self.line("#[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel, Serialize, Deserialize)]");
            }
            self.line(&format!("#[sea_orm(table_name = {table_name:?})]"));
            self.line("pub struct Model {");
            self.indent += 1;

            for field in &columns {
                if let Some(pk_attr) = find_attr(&field.node.attrs, "primary_key") {
                    let auto_inc = find_named_bool_arg(pk_attr, "auto_increment");
                    if auto_inc == Some(false) {
                        self.line("#[sea_orm(primary_key, auto_increment = false)]");
                    } else {
                        self.line("#[sea_orm(primary_key)]");
                    }
                }
                if has_attr(&field.node.attrs, "unique") {
                    self.line("#[sea_orm(unique)]");
                }
                if has_attr(&field.node.attrs, "nullable") {
                    self.line("#[sea_orm(nullable)]");
                }
                if let Some(def) = find_string_attr(&field.node.attrs, "default") {
                    self.line(&format!("#[sea_orm(default_value = {def:?})]"));
                }
                let ty = self.emit_type(&field.node.ty.node);
                self.line(&format!("pub {}: {ty},", field.node.name));
            }

            self.indent -= 1;
            self.line("}");
        }
        self.out.push('\n');
        self.line("#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]");
        if relations.is_empty() {
            self.line("pub enum Relation {}");
        } else {
            self.line("pub enum Relation {");
            self.indent += 1;
            for rel in &relations {
                match rel {
                    EntityRel::HasMany {
                        variant,
                        target_mod,
                        ..
                    } => {
                        self.line(&format!("#[sea_orm(has_many = \"super::{target_mod}::Entity\")]"));
                        self.line(&format!("{variant},"));
                    }
                    EntityRel::BelongsTo {
                        variant,
                        target_mod,
                        from_col,
                        to_col,
                        ..
                    } => {
                        self.line("#[sea_orm(");
                        self.indent += 1;
                        self.line(&format!("belongs_to = \"super::{target_mod}::Entity\","));
                        self.line(&format!("from = \"Column::{from_col}\","));
                        self.line(&format!("to = \"super::{target_mod}::Column::{to_col}\""));
                        self.indent -= 1;
                        self.line(")]");
                        self.line(&format!("{variant},"));
                    }
                }
            }
            self.indent -= 1;
            self.line("}");
        }

        // Emitir impl Related<...> para cada entidad destino única
        let mut emitted_targets = std::collections::HashSet::new();
        for rel in &relations {
            let (variant, target_mod) = match rel {
                EntityRel::HasMany { variant, target_mod, .. } => (variant, target_mod),
                EntityRel::BelongsTo { variant, target_mod, .. } => (variant, target_mod),
            };
            if emitted_targets.insert(target_mod.clone()) {
                self.out.push('\n');
                self.line(&format!("impl Related<super::{target_mod}::Entity> for Entity {{"));
                self.indent += 1;
                self.line("fn to() -> RelationDef {");
                self.indent += 1;
                self.line(&format!("Relation::{variant}.def()"));
                self.indent -= 1;
                self.line("}");
                self.indent -= 1;
                self.line("}");
            }
        }

        self.out.push('\n');
        self.line("impl ActiveModelBehavior for ActiveModel {}");
        self.out.push('\n');
        self.line("impl Entity {");
        self.indent += 1;
        self.line("pub async fn get_or_404(db: &sea_orm::DatabaseConnection, id: i64) -> Result<Model, flowrust_runtime::error::ApiError> {");
        self.indent += 1;
        self.line("Self::find_by_id(id)");
        self.line("    .one(db)");
        self.line("    .await?");
        self.line(&format!(
            "    .ok_or_else(|| flowrust_runtime::error::ApiError::not_found(\"{} not found\"))",
            entity.name
        ));
        self.indent -= 1;
        self.line("}");
        self.out.push('\n');
        self.line("pub async fn list_all(db: &sea_orm::DatabaseConnection) -> Result<Vec<Model>, flowrust_runtime::error::ApiError> {");
        self.indent += 1;
        self.line("Self::find().all(db).await.map_err(Into::into)");
        self.indent -= 1;
        self.line("}");
        self.out.push('\n');
        self.line("pub async fn delete_id(db: &sea_orm::DatabaseConnection, id: i64) -> Result<(), flowrust_runtime::error::ApiError> {");
        self.indent += 1;
        self.line("let _ = Self::get_or_404(db, id).await?;");
        self.line("Self::delete_by_id(id).exec(db).await?;");
        self.line("Ok(())");
        self.indent -= 1;
        self.line("}");
        for rel in &relations {
            match rel {
                EntityRel::BelongsTo { field_name, target_mod, .. } => {
                    self.out.push('\n');
                    self.line(&format!(
                        "pub async fn find_with_{field_name}(db: &sea_orm::DatabaseConnection, id: i64) -> Result<(Model, Option<super::{target_mod}::Model>), flowrust_runtime::error::ApiError> {{"
                    ));
                    self.indent += 1;
                    self.line("Self::find_by_id(id)");
                    self.line(&format!("    .find_also_related(super::{target_mod}::Entity)"));
                    self.line("    .one(db)");
                    self.line("    .await?");
                    self.line(&format!(
                        "    .ok_or_else(|| flowrust_runtime::error::ApiError::not_found(\"{} not found\"))",
                        entity.name
                    ));
                    self.indent -= 1;
                    self.line("}");
                }
                EntityRel::HasMany { field_name, target_mod, .. } => {
                    self.out.push('\n');
                    self.line(&format!(
                        "pub async fn find_with_{field_name}(db: &sea_orm::DatabaseConnection, id: i64) -> Result<(Model, Vec<super::{target_mod}::Model>), flowrust_runtime::error::ApiError> {{"
                    ));
                    self.indent += 1;
                    self.line("Self::find_by_id(id)");
                    self.line(&format!("    .find_with_related(super::{target_mod}::Entity)"));
                    self.line("    .all(db)");
                    self.line("    .await?");
                    self.line("    .into_iter()");
                    self.line("    .next()");
                    self.line(&format!(
                        "    .ok_or_else(|| flowrust_runtime::error::ApiError::not_found(\"{} not found\"))",
                        entity.name
                    ));
                    self.indent -= 1;
                    self.line("}");
                }
            }
        }
        self.indent -= 1;
        self.line("}");

        if !relations.is_empty() {
            self.out.push('\n');
            self.line("impl Model {");
            self.indent += 1;
            for rel in &relations {
                match rel {
                    EntityRel::BelongsTo { field_name, target_mod, .. } => {
                        self.line(&format!(
                            "pub async fn {field_name}(&self, db: &sea_orm::DatabaseConnection) -> Result<Option<super::{target_mod}::Model>, flowrust_runtime::error::ApiError> {{"
                        ));
                        self.indent += 1;
                        self.line(&format!(
                            "self.find_related(super::{target_mod}::Entity).one(db).await.map_err(Into::into)"
                        ));
                        self.indent -= 1;
                        self.line("}");
                    }
                    EntityRel::HasMany { field_name, target_mod, .. } => {
                        self.line(&format!(
                            "pub async fn {field_name}(&self, db: &sea_orm::DatabaseConnection) -> Result<Vec<super::{target_mod}::Model>, flowrust_runtime::error::ApiError> {{"
                        ));
                        self.indent += 1;
                        self.line(&format!(
                            "self.find_related(super::{target_mod}::Entity).all(db).await.map_err(Into::into)"
                        ));
                        self.indent -= 1;
                        self.line("}");
                    }
                }
            }
            self.indent -= 1;
            self.line("}");
        }
        self.indent -= 1;
        self.line("}");

        // Alias ergonómicos para uso directo desde FlowRust
        self.line(&format!("pub type {} = {mod_name}::Entity;", entity.name));
        self.line(&format!("pub type {}Model = {mod_name}::Model;", entity.name));
        self.line(&format!("pub type {}Column = {mod_name}::Column;", entity.name));
        self.line(&format!("pub type {}ActiveModel = {mod_name}::ActiveModel;", entity.name));
        Ok(())
    }

    fn emit_struct(&mut self, s: &StructDecl) -> Result<(), CompileError> {
        let is_service = s.fields.iter().any(|f| {
            let head = type_head_name(&f.node.ty.node);
            matches!(head.as_str(), "Arc" | "DatabaseConnection" | "Mediator" | "JwtConfig")
        });
        if is_service {
            self.line("#[derive(Clone)]");
        } else {
            self.line("#[derive(Debug, Clone, Serialize, Deserialize)]");
        }
        let g = format_generic_params(&s.generics);
        self.line(&format!("pub struct {}{g} {{", s.name));
        self.indent += 1;
        for field in &s.fields {
            let ty = self.emit_type(&field.node.ty.node);
            self.line(&format!("pub {}: {ty},", field.node.name));
        }
        self.indent -= 1;
        self.line("}");

        if !self.manual_validators.contains(&s.name)
            && let Some(checks) = self.declarative_validators.get(&s.name).cloned()
        {
            self.out.push('\n');
            self.line(&format!("impl{g} Validatable for {}{g} {{", s.name));
            self.indent += 1;
            self.line("fn validate(&self) -> Result<(), ApiError> {");
            self.indent += 1;
            for chk in checks {
                self.line(&chk);
            }
            self.line("Ok(())");
            self.indent -= 1;
            self.line("}");
            self.indent -= 1;
            self.line("}");
        }
        Ok(())
    }

    fn emit_interface(&mut self, iface: &InterfaceDecl) -> Result<(), CompileError> {
        self.line("#[async_trait]");
        self.line(&format!("pub trait {}: Send + Sync {{", iface.name));
        self.indent += 1;
        for m in &iface.methods {
            let sig = self.format_fn_sig(&m.node, false);
            self.line(&format!("{sig};"));
        }
        self.indent -= 1;
        self.line("}");
        Ok(())
    }

    fn emit_impl(&mut self, imp: &ImplDecl) -> Result<(), CompileError> {
        let target = self.emit_type(&imp.target.node);

        let is_validatable_impl = imp.trait_ref.is_none()
            && imp.items.iter().any(|it| {
                matches!(&it.node, ImplItem::Function(f) if f.sig.name == "validate" || f.sig.name == "validar")
            });

        if let Some(trait_ref) = &imp.trait_ref {
            let tr = self.emit_type(&trait_ref.node);
            if tr.starts_with("CommandHandler") || tr.starts_with("QueryHandler") {
                self.line("#[async_trait]");
            }
            self.line(&format!("impl {tr} for {target} {{"));
        } else if is_validatable_impl {
            self.line(&format!("impl Validatable for {target} {{"));
        } else {
            self.line(&format!("impl {target} {{"));
        }

        self.indent += 1;
        for item in &imp.items {
            match &item.node {
                ImplItem::TypeAlias { name, ty } => {
                    let ty_str = self.emit_type(&ty.node);
                    self.line(&format!("type {name} = {ty_str};"));
                }
                ImplItem::Function(f) => {
                    if is_validatable_impl
                        && (f.sig.name == "validate" || f.sig.name == "validar")
                    {
                        let mut normalized = f.clone();
                        normalized.sig.name = "validate".to_string();
                        let extra = self
                            .declarative_validators
                            .get(&target)
                            .cloned()
                            .unwrap_or_default();
                        self.emit_function_with_prelude(&normalized, false, &extra)?;
                    } else {
                        self.emit_function(f, false)?;
                    }
                }
            }
        }
        self.indent -= 1;
        self.line("}");
        Ok(())
    }

    fn emit_mod(&mut self, m: &ModDecl) -> Result<(), CompileError> {
        let is_route_group = find_string_attr(&m.attrs, "group").is_some();
        self.line(&format!("pub mod {} {{", m.name));
        self.indent += 1;
        self.line("use super::*;");
        self.out.push('\n');

        let mut routes: BTreeMap<String, Vec<(&'static str, String)>> = BTreeMap::new();

        for item in &m.items {
            if let Item::Function(f) = &item.node {
                for &(attr_name, axum_fn) in &[
                    ("get", "get"),
                    ("post", "post"),
                    ("patch", "patch"),
                    ("delete", "delete"),
                ] {
                    if let Some(path) = find_string_attr(&f.sig.attrs, attr_name) {
                        routes
                            .entry(path)
                            .or_default()
                            .push((axum_fn, f.sig.name.clone()));
                    }
                }
                self.emit_function(f, true)?;
                self.out.push('\n');
            } else {
                self.emit_item(&item.node)?;
            }
        }

        if is_route_group {
            self.line("pub fn router() -> Router<AppState> {");
            self.indent += 1;
            self.line("Router::new()");
            self.indent += 1;
            for (path, handlers) in &routes {
                let chain = handlers
                    .iter()
                    .enumerate()
                    .map(|(idx, (method, fn_name))| {
                        if idx == 0 {
                            format!("{method}({fn_name})")
                        } else {
                            format!(".{method}({fn_name})")
                        }
                    })
                    .collect::<String>();
                self.line(&format!(".route({path:?}, {chain})"));
            }
            self.indent -= 1;
            self.indent -= 1;
            self.line("}");
        }

        self.indent -= 1;
        self.line("}");
        Ok(())
    }

    fn emit_function(&mut self, f: &FnDecl, is_pub: bool) -> Result<(), CompileError> {
        self.emit_function_with_prelude(f, is_pub, &[])
    }

    fn emit_function_with_prelude(
        &mut self,
        f: &FnDecl,
        is_pub: bool,
        prelude_lines: &[String],
    ) -> Result<(), CompileError> {
        let sig = self.format_fn_sig(&f.sig, is_pub);
        self.line(&format!("{sig} {{"));
        self.indent += 1;

        for line in prelude_lines {
            self.line(line);
        }

        if let Some(attr) = find_attr(&f.sig.attrs, "require_role") {
            let roles = collect_string_args(attr);
            if !roles.is_empty() {
                let auth_param = find_auth_user_param_name(&f.sig.params).ok_or_else(|| {
                    CompileError::CodegenError {
                        message: format!(
                            "@require_role en '{}' requiere un parámetro de tipo AuthUser",
                            f.sig.name
                        ),
                    }
                })?;
                if roles.len() == 1 {
                    self.line(&format!("require_role(&{auth_param}, {:?})?;", roles[0]));
                } else {
                    let list = roles
                        .iter()
                        .map(|r| format!("{r:?}"))
                        .collect::<Vec<_>>()
                        .join(", ");
                    self.line(&format!("require_any_role(&{auth_param}, &[{list}])?;"));
                }
            }
        }

        let prev_ret_str = self.current_fn_returns_str;
        let prev_ret_str_list = self.current_fn_returns_str_list;
        self.current_fn_returns_str = f
            .sig
            .return_type
            .as_ref()
            .is_some_and(|t| self.emit_type(&t.node) == "String");
        self.current_fn_returns_str_list = f
            .sig
            .return_type
            .as_ref()
            .is_some_and(|t| self.emit_type(&t.node) == "Vec<String>");

        for stmt in &f.body {
            self.emit_stmt(&stmt.node)?;
        }

        self.current_fn_returns_str = prev_ret_str;
        self.current_fn_returns_str_list = prev_ret_str_list;
        self.indent -= 1;
        self.line("}");
        Ok(())
    }

    fn format_fn_sig(&self, sig: &FnSig, is_pub: bool) -> String {
        let vis = if is_pub { "pub " } else { "" };
        let async_kw = if sig.is_async { "async " } else { "" };
        let params = sig
            .params
            .iter()
            .map(|p| self.emit_param(&p.node))
            .collect::<Vec<_>>()
            .join(", ");
        let ret = match &sig.return_type {
            Some(ty) => format!(" -> {}", self.emit_type(&ty.node)),
            None => String::new(),
        };
        let g = format_generic_params(&sig.generics);
        format!("{vis}{async_kw}fn {}{g}({params}){ret}", sig.name)
    }

    fn emit_param(&self, param: &Param) -> String {
        match param {
            Param::SelfParam { by_ref, mutable } => match (by_ref, mutable) {
                (true, true) => "&mut self".to_string(),
                (true, false) => "&self".to_string(),
                (false, true) => "mut self".to_string(),
                (false, false) => "self".to_string(),
            },
            Param::Typed { pattern, ty } => {
                if let ParamPattern::Ident { name, by_ref, mutable } = pattern
                    && let TypeExpr::Named { path, generics } = &ty.node
                    && path.len() == 1
                {
                    let binding = match (*by_ref, *mutable) {
                        (true, false) => format!("ref {name}"),
                        (false, true) => format!("mut {name}"),
                        _ => name.clone(),
                    };
                    match path[0].as_str() {
                        "AppState" if generics.is_empty() => {
                            let ref_bind = if !*by_ref && !*mutable {
                                format!("ref {name}")
                            } else {
                                binding
                            };
                            return format!("State({ref_bind}): State<AppState>");
                        }
                        "Path" if generics.len() == 1 => {
                            let inner = self.emit_type(&generics[0].node);
                            return format!("Path({binding}): Path<{inner}>");
                        }
                        "Query" if generics.len() == 1 => {
                            let inner = self.emit_type(&generics[0].node);
                            return format!(
                                "axum::extract::Query({binding}): axum::extract::Query<{inner}>"
                            );
                        }
                        "Validated" | "ValidatedJson" if generics.len() == 1 => {
                            let inner = self.emit_type(&generics[0].node);
                            return format!("ValidatedJson({binding}): ValidatedJson<{inner}>");
                        }
                        _ => {}
                    }
                }
                let (pat_str, is_ref, is_mut) = self.emit_param_pattern(pattern);
                let mut ty_str = self.emit_type(&ty.node);
                if matches!(pattern, ParamPattern::Ident { .. }) {
                    if is_mut {
                        ty_str = format!("&mut {ty_str}");
                    } else if is_ref {
                        ty_str = if ty_str == "String" {
                            "&str".to_string()
                        } else {
                            format!("&{ty_str}")
                        };
                    }
                }
                format!("{pat_str}: {ty_str}")
            }
        }
    }

    fn emit_param_pattern(&self, pattern: &ParamPattern) -> (String, bool, bool) {
        match pattern {
            ParamPattern::Ident {
                name,
                by_ref,
                mutable,
            } => (name.clone(), *by_ref, *mutable),
            ParamPattern::TupleStruct { path, inner } => {
                let (inner_str, _, _) = self.emit_param_pattern(inner);
                let p = if path.len() == 1 && path[0] == "Query" {
                    "axum::extract::Query".to_string()
                } else {
                    path.join("::")
                };
                (format!("{p}({inner_str})"), false, false)
            }
        }
    }

    fn emit_type(&self, ty: &TypeExpr) -> String {
        match ty {
            TypeExpr::Unit => "()".to_string(),
            TypeExpr::Tuple(elems) => {
                let inner = elems
                    .iter()
                    .map(|e| self.emit_type(&e.node))
                    .collect::<Vec<_>>()
                    .join(", ");
                format!("({inner})")
            }
            TypeExpr::Named { path, generics } => {
                let base = if path.len() == 1 {
                    match path[0].as_str() {
                        "int" | "long" => "i64".to_string(),
                        "float" | "double" | "decimal" | "number" => "f64".to_string(),
                        "str" | "string" => "String".to_string(),
                        "byte" => "u8".to_string(),
                        "void" => "()".to_string(),
                        "bool" => "bool".to_string(),
                        "list" | "List" | "Array" => "Vec".to_string(),
                        "map" | "Map" | "Dict" | "Dictionary" => "HashMap".to_string(),
                        "DateTime" if generics.is_empty() => "DateTime<Utc>".to_string(),
                        "Guid" | "Uuid" if generics.is_empty() => "Uuid".to_string(),
                        "Db" | "DbContext" if generics.is_empty() => "Arc<DatabaseConnection>".to_string(),
                        "Validated" if !generics.is_empty() => "ValidatedJson".to_string(),
                        "Query" if !generics.is_empty() => "axum::extract::Query".to_string(),
                        other => other.to_string(),
                    }
                } else {
                    path.join("::")
                };
                if generics.is_empty() {
                    base
                } else {
                    let g = generics
                        .iter()
                        .map(|t| self.emit_type(&t.node))
                        .collect::<Vec<_>>()
                        .join(", ");
                    format!("{base}<{g}>")
                }
            }
        }
    }

    fn emit_stmt(&mut self, stmt: &Stmt) -> Result<(), CompileError> {
        match stmt {
            Stmt::Let {
                name,
                mutable,
                ty,
                value,
            } => {
                let mut_kw = if *mutable { "mut " } else { "" };
                let emitted_ty = ty.as_ref().map(|t| self.emit_type(&t.node));
                let ty_ann = emitted_ty
                    .as_ref()
                    .map(|t| format!(": {t}"))
                    .unwrap_or_default();
                let mut val = self.emit_expr(&value.node)?;
                if emitted_ty.as_deref() == Some("String") && matches!(value.node, Expr::Str(_)) {
                    val = format!("{val}.to_string()");
                }
                self.line(&format!("let {mut_kw}{name}{ty_ann} = {val};"));
            }
            Stmt::Return(expr) => match expr {
                Some(e) => {
                    let mut val = if self.current_fn_returns_str_list
                        && let Expr::List(elems) = &e.node
                    {
                        self.emit_string_list_expr(elems)?
                    } else {
                        self.emit_expr(&e.node)?
                    };
                    if self.current_fn_returns_str && matches!(e.node, Expr::Str(_)) {
                        val = format!("{val}.to_string()");
                    }
                    self.line(&format!("return {val};"));
                }
                None => self.line("return;"),
            },
            Stmt::If {
                condition,
                then_block,
                else_block,
            } => {
                let cond = self.emit_expr(&condition.node)?;
                self.line(&format!("if {cond} {{"));
                self.indent += 1;
                for s in then_block {
                    self.emit_stmt(&s.node)?;
                }
                self.indent -= 1;
                if let Some(eb) = else_block {
                    self.line("} else {");
                    self.indent += 1;
                    for s in eb {
                        self.emit_stmt(&s.node)?;
                    }
                    self.indent -= 1;
                }
                self.line("}");
            }
            Stmt::While { condition, body } => {
                let cond = self.emit_expr(&condition.node)?;
                self.line(&format!("while {cond} {{"));
                self.indent += 1;
                for s in body {
                    self.emit_stmt(&s.node)?;
                }
                self.indent -= 1;
                self.line("}");
            }
            Stmt::For { var, iter, body } => {
                let it = self.emit_expr(&iter.node)?;
                self.line(&format!("for {var} in {it} {{"));
                self.indent += 1;
                for s in body {
                    self.emit_stmt(&s.node)?;
                }
                self.indent -= 1;
                self.line("}");
            }
            Stmt::Match { scrutinee, arms } => {
                let sc = self.emit_expr(&scrutinee.node)?;
                self.line(&format!("match {sc} {{"));
                self.indent += 1;
                for arm in arms {
                    match &arm.body {
                        MatchBody::Expr(e) => {
                            let val = self.emit_expr(&e.node)?;
                            self.line(&format!("{} => {val},", arm.pattern));
                        }
                        MatchBody::Return(ret) => match ret {
                            Some(e) => {
                                let val = self.emit_expr(&e.node)?;
                                self.line(&format!("{} => return {val},", arm.pattern));
                            }
                            None => self.line(&format!("{} => return,", arm.pattern)),
                        },
                        MatchBody::Block(blk) => {
                            self.line(&format!("{} => {{", arm.pattern));
                            self.indent += 1;
                            for s in blk {
                                self.emit_stmt(&s.node)?;
                            }
                            self.indent -= 1;
                            self.line("}");
                        }
                    }
                }
                self.indent -= 1;
                self.line("}");
            }
            Stmt::Expr(e) => {
                let val = self.emit_expr(&e.node)?;
                self.line(&format!("{val};"));
            }
        }
        Ok(())
    }

    fn emit_expr(&self, expr: &Expr) -> Result<String, CompileError> {
        Ok(match expr {
            Expr::Unit => "()".to_string(),
            Expr::Int(v) => v.to_string(),
            Expr::Float(v) => v.to_string(),
            Expr::Str(s) => format!("{s:?}"),
            Expr::FStr(tpl) => emit_fstring(tpl)?,
            Expr::Bool(b) => b.to_string(),
            Expr::Ident(name) => name.clone(),
            Expr::Path(segs) => segs.join("::"),
            Expr::Unary { op, expr } => {
                let inner = self.emit_expr(&expr.node)?;
                match op {
                    UnaryOp::Not => format!("!({inner})"),
                    UnaryOp::Neg => format!("-({inner})"),
                }
            }
            Expr::Ref(inner) => format!("&{}", self.emit_expr(&inner.node)?),
            Expr::Binary { left, op, right } => {
                let l = self.emit_expr(&left.node)?;
                let mut r = self.emit_expr(&right.node)?;
                if *op == BinaryOp::NullCoalesce {
                    if matches!(right.node, Expr::Str(_)) {
                        r = format!("{r}.to_string()");
                    }
                    return Ok(format!("({l}).unwrap_or_else(|| {r})"));
                }
                let op_str = match op {
                    BinaryOp::NullCoalesce => unreachable!(),
                    BinaryOp::Or => "||",
                    BinaryOp::And => "&&",
                    BinaryOp::Eq => "==",
                    BinaryOp::NotEq => "!=",
                    BinaryOp::Lt => "<",
                    BinaryOp::LtEq => "<=",
                    BinaryOp::Gt => ">",
                    BinaryOp::GtEq => ">=",
                    BinaryOp::Add => "+",
                    BinaryOp::Sub => "-",
                    BinaryOp::Mul => "*",
                    BinaryOp::Div => "/",
                    BinaryOp::Mod => "%",
                };
                format!("{l} {op_str} {r}")
            }
            Expr::Call { callee, args } => {
                let c = self.emit_expr(&callee.node)?;
                let param_flags = self.fn_string_list_params.get(&c).cloned();
                let ref_flags = self.fn_ref_params.get(&c).cloned();
                let mut emitted_args = args
                    .iter()
                    .enumerate()
                    .map(|(idx, arg)| {
                        let mut val = if param_flags.as_ref().and_then(|f| f.get(idx)).copied() == Some(true)
                            && let Expr::List(elems) = &arg.node
                        {
                            self.emit_string_list_expr(elems)?
                        } else {
                            self.emit_expr(&arg.node)?
                        };
                        if ref_flags.as_ref().and_then(|f| f.get(idx)).copied() == Some(true)
                            && !matches!(arg.node, Expr::Ref(_))
                        {
                            val = format!("&{val}");
                        }
                        Ok(val)
                    })
                    .collect::<Result<Vec<_>, CompileError>>()?;
                if c == "paginate_select" && emitted_args.len() >= 2 && is_arc_db_expr(&emitted_args[1]) {
                    emitted_args[1] = format!("{}.as_ref()", emitted_args[1]);
                }
                let a = emitted_args.join(", ");
                if c == "assert" || c == "assert_eq" {
                    format!("{c}!({a})")
                } else {
                    format!("{c}({a})")
                }
            }
            Expr::MethodCall {
                receiver,
                method,
                args,
            } => {
                let r = self.emit_expr(&receiver.node)?;
                let mut emitted_args = args
                    .iter()
                    .map(|arg| self.emit_expr(&arg.node))
                    .collect::<Result<Vec<_>, _>>()?;
                if (is_seaorm_db_method(method)
                    || method.starts_with("find_with_")
                    || self.entity_relation_methods.contains(method))
                    && !emitted_args.is_empty()
                    && is_arc_db_expr(&emitted_args[0])
                {
                    emitted_args[0] = format!("{}.as_ref()", emitted_args[0]);
                }
                let a = emitted_args.join(", ");
                let sep = if is_static_type_or_path(&receiver.node) { "::" } else { "." };
                format!("{r}{sep}{method}({a})")
            }
            Expr::Field { receiver, field } => {
                let r = self.emit_expr(&receiver.node)?;
                let sep = if is_static_path_expr(&receiver.node) { "::" } else { "." };
                format!("{r}{sep}{field}")
            }
            Expr::Await(inner) => format!("{}.await", self.emit_expr(&inner.node)?),
            Expr::Try(inner) => format!("{}?", self.emit_expr(&inner.node)?),
            Expr::StructInit {
                path,
                fields,
                spread,
            } => {
                let struct_name = path.last().map(String::as_str).unwrap_or("");
                let is_active_model = struct_name.ends_with("ActiveModel");
                let str_fields = self.struct_string_fields.get(struct_name).cloned();
                let str_list_fields = self.struct_string_list_fields.get(struct_name).cloned();
                let mut parts = Vec::new();
                for f in fields {
                    let mut v = if let Expr::List(elems) = &f.value.node
                        && str_list_fields.as_ref().is_some_and(|sf| sf.contains(&f.name))
                    {
                        self.emit_string_list_expr(elems)?
                    } else {
                        self.emit_expr(&f.value.node)?
                    };
                    if matches!(f.value.node, Expr::Str(_))
                        && str_fields.as_ref().is_some_and(|sf| sf.contains(&f.name))
                    {
                        v = format!("{v}.to_string()");
                    }
                    if is_active_model && !is_active_value_expr(&v) {
                        if matches!(f.value.node, Expr::Str(_)) {
                            v = format!("{v}.to_string()");
                        }
                        v = format!("Set({v})");
                    }
                    parts.push(format!("{}: {v}", f.name));
                }
                if let Some(sp) = spread {
                    parts.push(format!("..{}", self.emit_expr(&sp.node)?));
                } else if is_active_model {
                    parts.push("..Default::default()".to_string());
                }
                format!("{} {{ {} }}", path.join("::"), parts.join(", "))
            }
            Expr::Tuple(elems) => {
                let inner = elems
                    .iter()
                    .map(|e| self.emit_expr(&e.node))
                    .collect::<Result<Vec<_>, _>>()?
                    .join(", ");
                format!("({inner})")
            }
            Expr::List(elems) => {
                let inner = elems
                    .iter()
                    .map(|e| self.emit_expr(&e.node))
                    .collect::<Result<Vec<_>, _>>()?
                    .join(", ");
                format!("vec![{inner}]")
            }
            Expr::Index { target, index } => {
                let t = self.emit_expr(&target.node)?;
                let idx = self.emit_expr(&index.node)?;
                format!("{t}[{idx}]")
            }
            Expr::Closure { params, body } => {
                let p = params.join(", ");
                let b = self.emit_expr(&body.node)?;
                format!("|{p}| {b}")
            }
        })
    }

    fn record_fn_string_list_params(&mut self, f: &FnDecl) {
        let flags: Vec<bool> = f
            .sig
            .params
            .iter()
            .map(|p| match &p.node {
                Param::Typed { ty, .. } => self.emit_type(&ty.node) == "Vec<String>",
                Param::SelfParam { .. } => false,
            })
            .collect();
        if flags.iter().any(|b| *b) {
            self.fn_string_list_params.insert(f.sig.name.clone(), flags);
        }
    }

    fn record_fn_ref_params(&mut self, f: &FnDecl) {
        let flags: Vec<bool> = f
            .sig
            .params
            .iter()
            .map(|p| match &p.node {
                Param::Typed { pattern, .. } => matches!(
                    pattern,
                    ParamPattern::Ident {
                        by_ref: true,
                        mutable: false,
                        ..
                    }
                ),
                Param::SelfParam { .. } => false,
            })
            .collect();
        if flags.iter().any(|b| *b) {
            self.fn_ref_params.insert(f.sig.name.clone(), flags);
        }
    }

    fn emit_string_list_expr(&self, elems: &[Spanned<Expr>]) -> Result<String, CompileError> {
        let inner = elems
            .iter()
            .map(|e| {
                let s = self.emit_expr(&e.node)?;
                if matches!(e.node, Expr::Str(_)) {
                    Ok(format!("{s}.to_string()"))
                } else {
                    Ok(s)
                }
            })
            .collect::<Result<Vec<_>, CompileError>>()?
            .join(", ");
        Ok(format!("vec![{inner}]"))
    }
}

fn emit_fstring(tpl: &str) -> Result<String, CompileError> {
    let mut fmt = String::new();
    let mut args = Vec::new();
    let mut chars = tpl.chars().peekable();

    while let Some(ch) = chars.next() {
        if ch == '{' {
            if chars.peek() == Some(&'{') {
                chars.next();
                fmt.push_str("{{");
                continue;
            }
            let mut expr = String::new();
            let mut closed = false;
            for inner in chars.by_ref() {
                if inner == '}' {
                    closed = true;
                    break;
                }
                expr.push(inner);
            }
            if !closed {
                return Err(CompileError::CodegenError {
                    message: format!("Llave '{{' sin cerrar en f-string: {tpl}"),
                });
            }
            fmt.push_str("{}");
            args.push(expr.trim().to_string());
        } else if ch == '}' {
            if chars.peek() == Some(&'}') {
                chars.next();
                fmt.push_str("}}");
            } else {
                return Err(CompileError::CodegenError {
                    message: format!("Llave '}}' inesperada en f-string: {tpl}"),
                });
            }
        } else {
            fmt.push(ch);
        }
    }

    if args.is_empty() {
        Ok(format!("format!({fmt:?})"))
    } else {
        Ok(format!("format!({fmt:?}, {})", args.join(", ")))
    }
}

enum EntityRel {
    HasMany {
        field_name: String,
        variant: String,
        target_mod: String,
    },
    BelongsTo {
        field_name: String,
        variant: String,
        target_mod: String,
        from_col: String,
        to_col: String,
    },
}

/// Resumen estructural de una entidad para inspección de migraciones.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntityMigrationSummary {
    pub entity: String,
    pub table: String,
    pub columns: Vec<String>,
    pub relations: Vec<String>,
}

/// Extrae el plan de migraciones desde las entidades declaradas en el AST.
pub fn generate_migration_plan(program: &Program) -> Vec<EntityMigrationSummary> {
    let mut plan = Vec::new();
    for item in &program.items {
        if let Item::Entity(e) = &item.node {
            let table = find_string_attr(&e.attrs, "table")
                .unwrap_or_else(|| to_snake_case(&e.name));
            let mut columns = Vec::new();
            let mut relations = Vec::new();
            for f in &e.fields {
                if has_attr(&f.node.attrs, "has_many") {
                    relations.push(format!("has_many: {}", f.node.name));
                } else if has_attr(&f.node.attrs, "belongs_to") {
                    relations.push(format!("belongs_to: {}", f.node.name));
                } else {
                    columns.push(f.node.name.clone());
                }
            }
            plan.push(EntityMigrationSummary {
                entity: e.name.clone(),
                table,
                columns,
                relations,
            });
        }
    }
    plan
}

/// Genera DDL SQL (`CREATE TABLE IF NOT EXISTS`) legible para inspección desde CLI.
pub fn generate_migration_sql(program: &Program) -> String {
    generate_migration_steps(program)
        .into_iter()
        .map(|(_, up, _)| format!("{up};\n\n"))
        .collect()
}

/// Genera pasos de migración `(id, up_sql, down_sql)` desde las entidades del AST.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DbDialect {
    Sqlite,
    Postgres,
    Mysql,
}

pub fn generate_migration_steps(program: &Program) -> Vec<(String, String, String)> {
    generate_migration_steps_for_dialect(program, DbDialect::Sqlite)
}

pub fn column_sql_definition(f: &FieldDecl, dialect: DbDialect) -> String {
    let is_pk = has_attr(&f.attrs, "primary_key");
    let is_unique = has_attr(&f.attrs, "unique");
    let auto_inc = is_pk
        && f.attrs
            .iter()
            .find(|a| a.node.name == "primary_key")
            .and_then(|a| find_named_bool_arg(&a.node, "auto_increment"))
            != Some(false);

    if auto_inc {
        return match dialect {
            DbDialect::Sqlite => format!("{} INTEGER PRIMARY KEY AUTOINCREMENT NOT NULL", f.name),
            DbDialect::Postgres => format!("{} BIGSERIAL PRIMARY KEY NOT NULL", f.name),
            DbDialect::Mysql => format!("{} BIGINT AUTO_INCREMENT PRIMARY KEY NOT NULL", f.name),
        };
    }

    let base_sql = sql_type_for(&f.ty.node);
    let col_sql = if base_sql == "TEXT" && (is_pk || is_unique) {
        "VARCHAR(255)"
    } else {
        base_sql
    };
    let mut col_def = format!("{} {col_sql}", f.name);
    if is_pk {
        col_def.push_str(" PRIMARY KEY");
    }
    if is_unique {
        col_def.push_str(" UNIQUE");
    }
    if !is_option_type(&f.ty.node) && !has_attr(&f.attrs, "nullable") {
        col_def.push_str(" NOT NULL");
    }
    col_def
}

pub fn generate_migration_steps_for_dialect(
    program: &Program,
    dialect: DbDialect,
) -> Vec<(String, String, String)> {
    let mut entity_tables: BTreeMap<String, String> = BTreeMap::new();
    for item in &program.items {
        if let Item::Entity(e) = &item.node {
            let tbl = find_string_attr(&e.attrs, "table").unwrap_or_else(|| to_snake_case(&e.name));
            entity_tables.insert(e.name.clone(), tbl);
        }
    }

    let mut steps = Vec::new();
    let mut idx = 1usize;
    for item in &program.items {
        if let Item::Entity(e) = &item.node {
            let table = entity_tables
                .get(&e.name)
                .cloned()
                .unwrap_or_else(|| to_snake_case(&e.name));
            let mut defs = Vec::new();
            let mut fks = Vec::new();
            let mut indexes = Vec::new();

            for f in &e.fields {
                if has_attr(&f.node.attrs, "belongs_to") {
                    if let (Some(target_ent), Some(from_col), Some(to_col)) = (
                        find_named_string_attr(&f.node.attrs, "belongs_to", "entity"),
                        find_named_string_attr(&f.node.attrs, "belongs_to", "from"),
                        find_named_string_attr(&f.node.attrs, "belongs_to", "to"),
                    ) {
                        let target_tbl = entity_tables
                            .get(&target_ent)
                            .cloned()
                            .unwrap_or_else(|| to_snake_case(&target_ent));
                        fks.push(format!(
                            "    FOREIGN KEY ({from_col}) REFERENCES {target_tbl}({to_col})"
                        ));
                    }
                    continue;
                }
                if has_attr(&f.node.attrs, "has_many") {
                    continue;
                }
                defs.push(format!("    {}", column_sql_definition(&f.node, dialect)));
                if has_attr(&f.node.attrs, "index") {
                    indexes.push(f.node.name.clone());
                }
            }
            defs.extend(fks);

            let id = format!("{idx:03}_create_{table}");
            let mut up_sql = format!("CREATE TABLE IF NOT EXISTS {table} (\n{}\n)", defs.join(",\n"));
            let mut down_stmts = Vec::new();
            for col in &indexes {
                up_sql.push_str(&format!(
                    ";\nCREATE INDEX IF NOT EXISTS idx_{table}_{col} ON {table} ({col})"
                ));
                down_stmts.push(format!("DROP INDEX IF EXISTS idx_{table}_{col}"));
            }
            down_stmts.push(format!("DROP TABLE IF EXISTS {table}"));
            let down_sql = down_stmts.join(";\n");
            steps.push((id, up_sql, down_sql));
            idx += 1;
        }
    }
    steps
}

fn collect_declarative_checks(s: &StructDecl) -> Result<Vec<String>, CompileError> {
    let mut checks = Vec::new();
    for field in &s.fields {
        let fname = &field.node.name;
        for attr in &field.node.attrs {
            match attr.node.name.as_str() {
                "not_empty" => {
                    checks.push(format!(
                        "if self.{fname}.trim().is_empty() {{ return Err(ApiError::validation({fname:?}, \"Field must not be empty\")); }}"
                    ));
                }
                "min_len" => {
                    if let Some(AttrArg::Positional(expr)) = attr.node.args.first()
                        && let Expr::Int(n) = expr.node
                    {
                        checks.push(format!(
                            "if self.{fname}.trim().chars().count() < {n} {{ return Err(ApiError::validation({fname:?}, \"Must be at least {n} characters\")); }}"
                        ));
                    }
                }
                "max_len" => {
                    if let Some(AttrArg::Positional(expr)) = attr.node.args.first()
                        && let Expr::Int(n) = expr.node
                    {
                        checks.push(format!(
                            "if self.{fname}.trim().chars().count() > {n} {{ return Err(ApiError::validation({fname:?}, \"Must be at most {n} characters\")); }}"
                        ));
                    }
                }
                "email" => {
                    checks.push(format!(
                        "if !self.{fname}.contains('@') || !self.{fname}.contains('.') {{ return Err(ApiError::validation({fname:?}, \"Invalid email format\")); }}"
                    ));
                }
                "range" => {
                    if let (
                        Some(AttrArg::Positional(min_e)),
                        Some(AttrArg::Positional(max_e)),
                    ) = (attr.node.args.first(), attr.node.args.get(1))
                        && let (Expr::Int(min_v), Expr::Int(max_v)) = (&min_e.node, &max_e.node)
                    {
                        checks.push(format!(
                            "if self.{fname} < {min_v} || self.{fname} > {max_v} {{ return Err(ApiError::validation({fname:?}, \"Value must be between {min_v} and {max_v}\")); }}"
                        ));
                    }
                }
                _ => {}
            }
        }
    }
    Ok(checks)
}

fn sql_type_for(ty: &TypeExpr) -> &'static str {
    match ty {
        TypeExpr::Named { path, generics } => match path.last().map(String::as_str) {
            Some("Option") => generics.first().map(|g| sql_type_for(&g.node)).unwrap_or("TEXT"),
            Some("int" | "long" | "byte") => "INTEGER",
            Some("float" | "double" | "decimal" | "number") => "REAL",
            Some("bool") => "BOOLEAN",
            Some("DateTime") => "TIMESTAMP",
            _ => "TEXT",
        },
        _ => "TEXT",
    }
}

fn is_option_type(ty: &TypeExpr) -> bool {
    matches!(ty, TypeExpr::Named { path, .. } if path.last().map(String::as_str) == Some("Option"))
}

fn find_attr<'a>(attrs: &'a [Spanned<Attribute>], name: &str) -> Option<&'a Attribute> {
    attrs.iter().find(|a| a.node.name == name).map(|a| &a.node)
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

fn sanitize_test_name(name: &str, idx: usize) -> String {
    let mut slug: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '_'
            }
        })
        .collect();
    while slug.contains("__") {
        slug = slug.replace("__", "_");
    }
    let slug = slug.trim_matches('_');
    if slug.is_empty() {
        format!("test_{idx}")
    } else {
        format!("test_{slug}")
    }
}

fn is_static_type_or_path(expr: &Expr) -> bool {
    match expr {
        Expr::Ident(name) => name.chars().next().is_some_and(|c| c.is_ascii_uppercase()),
        Expr::Path(_) => true,
        _ => false,
    }
}

fn is_static_path_expr(expr: &Expr) -> bool {
    match expr {
        Expr::Ident(name) => name.chars().next().is_some_and(|c| c.is_ascii_uppercase()),
        Expr::Path(_) => true,
        Expr::Field { receiver, field } => {
            is_static_path_expr(&receiver.node)
                && field.chars().next().is_some_and(|c| c.is_ascii_uppercase())
        }
        _ => false,
    }
}

fn has_attr(attrs: &[Spanned<Attribute>], name: &str) -> bool {
    attrs.iter().any(|a| a.node.name == name)
}

fn find_string_attr(attrs: &[Spanned<Attribute>], name: &str) -> Option<String> {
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

fn collect_string_args(attr: &Attribute) -> Vec<String> {
    attr.args
        .iter()
        .filter_map(|arg| match arg {
            AttrArg::Positional(expr) => match &expr.node {
                Expr::Str(s) => Some(s.clone()),
                _ => None,
            },
            _ => None,
        })
        .collect()
}

fn find_auth_user_param_name(params: &[Spanned<Param>]) -> Option<String> {
    for p in params {
        if let Param::Typed {
            pattern: ParamPattern::Ident { name, .. },
            ty,
        } = &p.node
            && type_head_name(&ty.node) == "AuthUser"
        {
            return Some(name.clone());
        }
    }
    None
}

fn find_named_string_attr(attrs: &[Spanned<Attribute>], name: &str, key: &str) -> Option<String> {
    let attr = find_attr(attrs, name)?;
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

fn find_named_bool_arg(attr: &Attribute, key: &str) -> Option<bool> {
    for arg in &attr.args {
        if let AttrArg::Named { key: k, value } = arg
            && k == key
            && let Expr::Bool(b) = &value.node
        {
            return Some(*b);
        }
    }
    None
}

fn to_pascal_case(s: &str) -> String {
    s.split('_')
        .filter(|part| !part.is_empty())
        .map(|part| {
            let norm = if part.len() > 1 && part.chars().all(|c| !c.is_lowercase()) {
                part.to_lowercase()
            } else {
                part.to_string()
            };
            let mut chars = norm.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                None => String::new(),
            }
        })
        .collect()
}

fn type_head_name(ty: &TypeExpr) -> String {
    match ty {
        TypeExpr::Named { path, .. } => path.last().cloned().unwrap_or_default(),
        _ => String::new(),
    }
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
    use crate::compile_to_rust;

    #[test]
    fn translates_types_operators_fstrings_and_borrows() {
        let src = r#"
interface Greeter {
    async fn greet(ref self, ref name: str) -> str
}

fn check_items(mut items: list[int], active: bool) -> str {
    if not active or items.is_empty() {
        return f"vacio: {items.len()}"
    }
    return "ok"
}
"#;
        let rust = compile_to_rust(src).unwrap();
        assert!(rust.contains("pub trait Greeter: Send + Sync"));
        assert!(rust.contains("async fn greet(&self, name: &str) -> String;"));
        assert!(rust.contains("fn check_items(items: &mut Vec<i64>, active: bool) -> String"));
        assert!(rust.contains("if !(active) || items.is_empty()"));
        assert!(rust.contains("format!(\"vacio: {}\", items.len())"));
    }

    #[test]
    fn transpiles_tasks_api_example() {
        let src = include_str!("../../../examples/tasks_api/src/main.fr");
        let rust = super::generate_executable_rust(&crate::parse_source(src).unwrap()).unwrap();
        assert!(rust.contains("pub mod task"));
        assert!(rust.contains("impl Validatable for CreateTaskDto"));
        assert!(rust.contains("require_role(&auth, \"member\")?;"));
        assert!(rust.contains(".route(\"/api/v1/tasks\", get(tasks_routes::list_my_tasks).post(tasks_routes::create_task))"));
    }

    #[test]
    fn emits_seaorm_relations_and_migration_sql() {
        let src = r#"
@table("users")
entity User {
    @primary_key
    id: int
    @unique
    email: str
    @has_many(entity = "Task")
    tasks: list[Task]
}

@table("tasks")
entity Task {
    @primary_key(auto_increment = false)
    id: int
    owner_id: int
    @belongs_to(entity = "User", from = "owner_id", to = "id")
    owner: Option[User]
}
"#;
        let program = crate::parse_source(src).unwrap();
        let rust = super::generate_rust(&program).unwrap();
        assert!(rust.contains("has_many = \"super::task::Entity\""));
        assert!(rust.contains("belongs_to = \"super::user::Entity\""));
        assert!(rust.contains("impl Related<super::user::Entity> for Entity"));
        assert!(rust.contains("auto_increment = false"));

        let sql = super::generate_migration_sql(&program);
        assert!(sql.contains("CREATE TABLE IF NOT EXISTS users"));
        assert!(sql.contains("email VARCHAR(255) UNIQUE NOT NULL"));
        assert!(!sql.contains("tasks TEXT"));
    }

    #[test]
    fn generates_declarative_and_combined_validation_and_patch_delete_routes() {
        let src = r#"
struct RegisterDto {
    @email
    email: str
    @min_len(8)
    @max_len(64)
    password: str
    @range(18, 120)
    age: int
}

struct UpdateDto {
    @not_empty
    title: str
}

impl UpdateDto {
    fn validate(ref self) -> Result[(), ApiError] {
        if self.title == "forbidden" {
            return Err(ApiError::validation("title", "Title is reserved"))
        }
        return Ok(())
    }
}

@group("/api/v1/items")
mod item_routes {
    @patch("/{id}")
    async fn update_item(Path(id): Path[int], ValidatedJson(dto): ValidatedJson[UpdateDto]) -> Result[StatusCode, ApiError] {
        return Ok(StatusCode::OK)
    }

    @delete("/{id}")
    async fn delete_item(Path(id): Path[int]) -> Result[StatusCode, ApiError] {
        return Ok(StatusCode::NO_CONTENT)
    }
}
"#;
        let rust = compile_to_rust(src).unwrap();
        assert!(rust.contains("impl Validatable for RegisterDto"));
        assert!(rust.contains("Invalid email format"));
        assert!(rust.contains("Must be at least 8 characters"));
        assert!(rust.contains("Value must be between 18 and 120"));
        assert!(rust.contains("impl Validatable for UpdateDto"));
        assert!(rust.contains("Field must not be empty"));
        assert!(rust.contains("Title is reserved"));
        assert!(rust.contains(".route(\"/{id}\", patch(update_item).delete(delete_item))"));
    }

    #[test]
    fn converts_dot_static_access_to_double_colon() {
        let src = r#"
fn demo(user_id: int) -> Result[StatusCode, ApiError] {
    let m = Mediator.new()
    let q = Task.find().filter(TaskColumn.OwnerId.eq(user_id))
    let d = Default.default()
    if user_id < 0 {
        return Err(ApiError.bad_request("invalid"))
    }
    return Ok(StatusCode.CREATED)
}
"#;
        let rust = compile_to_rust(src).unwrap();
        assert!(rust.contains("Mediator::new()"));
        assert!(rust.contains("Task::find().filter(TaskColumn::OwnerId.eq(user_id))"));
        assert!(rust.contains("Default::default()"));
        assert!(rust.contains("ApiError::bad_request(\"invalid\")"));
        assert!(rust.contains("StatusCode::CREATED"));
    }

    #[test]
    fn emits_enum_match_list_literal_and_indexing() {
        let src = r#"
enum Priority {
    Low,
    Medium,
    High,
}

fn label(p: Priority) -> str {
    let levels = ["baja", "media", "alta"]
    match p {
        Priority.Low => return levels[0]
        Priority.Medium => return levels[1]
        Priority.High => {
            return levels[2]
        }
    }
}
"#;
        let rust = compile_to_rust(src).unwrap();
        assert!(rust.contains("pub enum Priority"));
        assert!(rust.contains("let levels = vec![\"baja\", \"media\", \"alta\"];"));
        assert!(rust.contains("match p"));
        assert!(rust.contains("Priority::Low => return levels[0],"));
    }

    #[test]
    fn emits_flowrust_test_blocks_and_assertions() {
        let src = r#"
test "dto validation rejects short title" {
    let title = "ok"
    assert(title.len() < 3)
    assert_eq(title, "ok")
}
"#;
        let rust = compile_to_rust(src).unwrap();
        assert!(rust.contains("#[cfg(test)]"));
        assert!(rust.contains("mod flowrust_tests"));
        assert!(rust.contains("async fn test_dto_validation_rejects_short_title()"));
        assert!(rust.contains("assert!(title.len() < 3);"));
        assert!(rust.contains("assert_eq!(title, \"ok\");"));
    }

    #[test]
    fn emits_fluent_validator_for_dto() {
        let src = r#"
struct RegisterDto {
    email: str
    password: str
    strict: bool
}

validator RegisterValidator for RegisterDto {
    rule_for(email)
        .not_empty()
        .email()
        .with_message("Correo inválido")

    when(self.strict) {
        rule_for(password).min_len(12)
    }
}
"#;
        let rust = compile_to_rust(src).unwrap();
        assert!(rust.contains("pub struct RegisterValidator;"));
        assert!(rust.contains("impl Validatable for RegisterDto"));
        assert!(rust.contains("let mut __validator = FluentValidator::new();"));
        assert!(rust.contains("__validator.rule_for(\"email\", &self.email).not_empty().email().with_message(\"Correo inválido\");"));
        assert!(rust.contains("if self.strict {"));
        assert!(rust.contains("__validator.rule_for(\"password\", &self.password).min_len(12);"));
    }

    #[test]
    fn emits_ergonomic_string_coercion_db_ref_and_active_model() {
        let src = r#"
struct NoteDto {
    title: str
}

fn greet() -> str {
    let s: str = "hola"
    return "mundo"
}

async fn save_note(self_like: NoteDto) {
    let dto = NoteDto { title: "nota" }
    let m = NoteActiveModel { title: dto.title }
    let _ = m.insert(self.db).await
    let _ = paginate_select(Note.find(), state.db, ref q).await
}
"#;
        let rust = compile_to_rust(src).unwrap();
        assert!(rust.contains("let s: String = \"hola\".to_string();"));
        assert!(rust.contains("return \"mundo\".to_string();"));
        assert!(rust.contains("NoteDto { title: \"nota\".to_string() }"));
        assert!(rust.contains("NoteActiveModel { title: Set(dto.title), ..Default::default() }"));
        assert!(rust.contains("m.insert(self.db.as_ref()).await"));
        assert!(rust.contains("paginate_select(Note::find(), state.db.as_ref(), &q).await"));
    }

    #[test]
    fn wires_jobs_and_redis_realtime_into_app_state_when_enabled() {
        let src = r#"
@group("/api/v1")
mod ping_routes {
    @get("/ping")
    async fn ping() -> Result[StatusCode, ApiError] {
        return Ok(StatusCode.OK)
    }
}
"#;
        let program = crate::parse_source(src).unwrap();
        let cfg = super::CodegenConfig {
            enable_jobs: true,
            enable_redis_realtime: true,
            mysql_mode: false,
        };
        let rust = super::generate_executable_rust_with_config(&program, &cfg).unwrap();
        assert!(rust.contains("pub jobs: DatabaseJobStore,"));
        assert!(rust.contains("pub realtime: RealtimeHub,"));
        assert!(rust.contains("jobs.ensure_table().await?;"));
        assert!(rust.contains("RedisRealtimeBackend::connect(r_url, &cfg.realtime_channel, 64)?"));
    }

    #[test]
    fn emits_deduplicated_rust_use_statements_from_fr() {
        let src = r#"
use reqwest.Client
use chrono.{DateTime, Utc}
use reqwest::Client

fn ping() -> str {
    return "ok"
}
"#;
        let rust = compile_to_rust(src).unwrap();
        assert!(rust.contains("use reqwest::Client;"));
        assert!(rust.contains("use chrono::{DateTime, Utc};"));
        assert_eq!(rust.matches("use reqwest::Client;").count(), 1);
    }

    #[test]
    fn emits_modern_colon_return_common_types_short_extractors_and_get_or_404() {
        let src = r#"
@table("items")
entity Item {
    @primary_key
    id: long
    name: string
    price: double
    flags: byte
    created_at: DateTime
    external_id: Guid
}

struct CreateItemDto {
    name: string
    tags: List[string]
    meta: Dictionary[string, string]
}

fn log_msg(msg: string): void {
    let _x = msg
}

@group("/api/v1/items")
mod items_routes {
    @post("/{id}")
    async fn update_item(
        state: AppState,
        id: Path[long],
        dto: Validated[CreateItemDto]
    ): ApiResult[ItemModel] {
        let found = Item.get_or_404(state.db, id).await?
        return ok(found)
    }
}
"#;
        let rust = compile_to_rust(src).unwrap();
        assert!(rust.contains("pub id: i64,"));
        assert!(rust.contains("pub name: String,"));
        assert!(rust.contains("pub price: f64,"));
        assert!(rust.contains("pub flags: u8,"));
        assert!(rust.contains("pub created_at: DateTime<Utc>,"));
        assert!(rust.contains("pub external_id: Uuid,"));
        assert!(rust.contains("pub tags: Vec<String>,"));
        assert!(rust.contains("pub meta: HashMap<String, String>,"));
        assert!(rust.contains("fn log_msg(msg: String) -> ()"));
        assert!(rust.contains("State(ref state): State<AppState>"));
        assert!(rust.contains("Path(id): Path<i64>"));
        assert!(rust.contains("ValidatedJson(dto): ValidatedJson<CreateItemDto>"));
        assert!(rust.contains("-> ApiResult<ItemModel>"));
        assert!(rust.contains("pub async fn get_or_404("));
        assert!(rust.contains("Item::get_or_404(state.db.as_ref(), id).await?"));
        let program = crate::parse_source(src).unwrap();
        let steps = super::generate_migration_steps(&program);
        assert_eq!(steps.len(), 1);
        assert!(steps[0].1.contains("id INTEGER PRIMARY KEY"));
        assert!(steps[0].1.contains("price REAL NOT NULL"));
        assert!(steps[0].1.contains("flags INTEGER NOT NULL"));
        assert!(steps[0].1.contains("created_at TIMESTAMP NOT NULL"));
        assert!(steps[0].1.contains("external_id TEXT NOT NULL"));
    }

    #[test]
    fn coerces_string_lists_and_emits_orm_relation_helpers() {
        let src = r#"entity User {
    @primary_key
    id: long
    @has_many(entity = "Task")
    tasks: List[Task]
}

entity Task {
    @primary_key
    id: long
    owner_id: long
    @belongs_to(entity = "User", from = "owner_id", to = "id")
    owner: User
}

struct RoleDto {
    roles: List[string]
}

fn assign_roles(roles: List[string]): long {
    return 1
}

async fn demo(state: AppState): void {
    let tok = issue_token(ref state.jwt, "1", ["member", "editor"])?
    let _r = assign_roles(["admin"])
    let _dto = RoleDto { roles: ["viewer"] }
    let pair = Task.find_with_owner(state.db, 1).await?
    let _tasks = User.find_with_tasks(state.db, 1).await?
    let task = Task.get_or_404(state.db, 1).await?
    let _owner2 = task.owner(state.db).await?
}
"#;
        let rust = compile_to_rust(src).unwrap();
        assert!(rust.contains("vec![\"member\".to_string(), \"editor\".to_string()]"));
        assert!(rust.contains("assign_roles(vec![\"admin\".to_string()])"));
        assert!(rust.contains("roles: vec![\"viewer\".to_string()]"));
        assert!(rust.contains("pub async fn find_with_owner("));
        assert!(rust.contains("pub async fn find_with_tasks("));
        assert!(rust.contains("pub async fn owner(&self, db: &sea_orm::DatabaseConnection)"));
        assert!(rust.contains("pub async fn tasks(&self, db: &sea_orm::DatabaseConnection)"));
        assert!(rust.contains("Task::find_with_owner(state.db.as_ref(), 1).await?"));
        assert!(rust.contains("task.owner(state.db.as_ref()).await?"));
    }

    #[test]
    fn spawns_native_cron_tasks_on_startup() {
        let src = r#"@cron("*/5 * * * *")
async fn cleanup_expired(state: AppState): void {
    let _db = state.db
}

@group("/api/v1/health")
mod health_routes {
    @get("/")
    async fn ping(): ApiResult[string] {
        return ok("pong")
    }
}
"#;
        let program = crate::parse_source(src).unwrap();
        let rust = super::generate_executable_rust(&program).unwrap();
        assert!(rust.contains("flowrust_runtime::cron::spawn_cron_task(\"cleanup_expired\", \"*/5 * * * *\""));
        assert!(rust.contains("cleanup_expired(st).await"));
    }

    #[test]
    fn emits_mysql_tolerant_from_query_result_when_mysql_mode_enabled() {
        let src = r#"@table("myapp_empresa")
entity MyappEmpresa {
    @primary_key
    id: long
    RNC: Option[string]
    precio: double
    version_permisos: long
}
"#;
        let program = crate::parse_source(src).unwrap();
        let default_rust = super::generate_rust(&program).unwrap();
        assert!(default_rust.contains("DeriveEntityModel"));
        assert!(!default_rust.contains("__flowrust_mysql_get_i64"));

        let mysql_cfg = super::CodegenConfig {
            mysql_mode: true,
            ..Default::default()
        };
        let mysql_rust = super::generate_rust_with_config(&program, &mysql_cfg).unwrap();
        assert!(mysql_rust.contains("__flowrust_mysql_get_i64"));
        assert!(mysql_rust.contains("__flowrust_mysql_get_f64"));
        assert!(mysql_rust.contains("__flowrust_mysql_get_opt_string"));
        assert!(mysql_rust.contains("sea_orm::prelude::DateTimeUtc"));
        assert!(mysql_rust.contains("sea_orm::prelude::Uuid"));
        assert!(mysql_rust.contains("impl sea_orm::FromQueryResult for Model"));
        assert!(mysql_rust.contains("Column::Rnc"));
        assert!(!mysql_rust.contains("DeriveEntityModel"));
    }

    #[test]
    fn custom_generic_api_result_type_alias_and_struct_codegen() {
        let src = r#"
struct MiEnvelope[T] {
    ok: bool
    msg: string
    payload: T
}

type MiResult[T] = Result[Json[MiEnvelope[T]], ApiError]

fn mi_ok[T](payload: T, msg: string): MiResult[T] {
    return Ok(Json(MiEnvelope { ok: true, msg: msg, payload: payload }))
}
"#;
        let program = crate::parse_source(src).unwrap();
        crate::typecheck::check_program(&program).unwrap();
        let rust = super::generate_rust(&program).unwrap();
        assert!(rust.contains("pub struct MiEnvelope<T>"));
        assert!(rust.contains("pub type MiResult<T> = Result<Json<MiEnvelope<T>>, ApiError>;"));
        assert!(rust.contains("fn mi_ok<T>(payload: T, msg: String) -> MiResult<T>"));
    }

    #[test]
    fn dotnet_style_beginner_ergonomics_are_backwards_compatible() {
        let src = r#"entity Note {
    @primary_key
    id: long
    title: string
    summary: string?
}

struct NoteService {
    db: DbContext
}

fn check_secret(in secret: string): string {
    return secret.to_string()
}

fn default_roles(): List[string] {
    return ["member", "reader"]
}

async fn demo(state: AppState, raw_secret: string, opt: string?): ApiResult[string] {
    let _a = check_secret(raw_secret)
    let _b = check_secret(ref raw_secret)
    let _h = hash_password(raw_secret)?
    let _roles = default_roles()
    let _notes = Note.list_all(state.db).await?
    Note.delete_id(state.db, 1).await?
    let label = opt ?? "sin resumen"
    return ok(label)
}
"#;
        let program = crate::parse_source(src).unwrap();
        crate::typecheck::check_program(&program).unwrap();
        let rust = super::generate_rust(&program).unwrap();
        assert!(rust.contains("pub summary: Option<String>,"));
        assert!(rust.contains("pub db: Arc<DatabaseConnection>,"));
        assert!(rust.contains("fn check_secret(secret: &str) -> String"));
        assert!(rust.contains("return vec![\"member\".to_string(), \"reader\".to_string()];"));
        assert!(rust.contains("check_secret(&raw_secret)"));
        assert!(rust.contains("hash_password(&raw_secret)?"));
        assert!(rust.contains("Note::list_all(state.db.as_ref()).await?"));
        assert!(rust.contains("Note::delete_id(state.db.as_ref(), 1).await?"));
        assert!(rust.contains("(opt).unwrap_or_else(|| \"sin resumen\".to_string())"));
    }
}

fn format_generic_params(generics: &[String]) -> String {
    if generics.is_empty() {
        String::new()
    } else {
        format!("<{}>", generics.join(", "))
    }
}

fn is_seaorm_db_method(method: &str) -> bool {
    matches!(
        method,
        "insert"
            | "update"
            | "delete"
            | "save"
            | "all"
            | "one"
            | "exec"
            | "count"
            | "paginate"
            | "get_or_404"
            | "list_all"
            | "delete_id"
    )
}

fn is_arc_db_expr(expr: &str) -> bool {
    expr == "self.db" || expr == "state.db"
}

fn is_active_value_expr(expr: &str) -> bool {
    expr.starts_with("Set(") || expr.starts_with("Unchanged(") || expr == "NotSet"
}
