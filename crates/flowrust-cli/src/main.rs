use std::{
    fs,
    path::{Path, PathBuf},
    process::{self, Command},
};

use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(name = "flowrust", version, about = "CLI del framework y compilador FlowRust")]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Muestra el estado actual del compilador
    Status,
    /// Crea un nuevo proyecto FlowRust (`basic` o `vertical-slice`)
    New {
        name: String,
        #[arg(long, default_value = "basic")]
        template: String,
    },
    /// Verifica sintaxis, contratos y generación de código de un archivo .fr
    Check {
        #[arg(default_value = "src/main.fr")]
        path: PathBuf,
    },
    /// Transpila y compila el proyecto .fr a binario Rust
    Build {
        #[arg(default_value = "src/main.fr")]
        path: PathBuf,
        #[arg(long)]
        offline: bool,
        #[arg(long)]
        runtime_path: Option<PathBuf>,
    },
    /// Transpila, compila y ejecuta la aplicación FlowRust
    Run {
        #[arg(default_value = "src/main.fr")]
        path: PathBuf,
        #[arg(long)]
        offline: bool,
        #[arg(long)]
        runtime_path: Option<PathBuf>,
        #[arg(long)]
        watch: bool,
    },
    /// Ejecuta la aplicación en modo desarrollo con recarga automática al guardar (.fr)
    Dev {
        #[arg(default_value = "src/main.fr")]
        path: PathBuf,
        #[arg(long)]
        offline: bool,
        #[arg(long)]
        runtime_path: Option<PathBuf>,
    },
    /// Inspecciona o genera migraciones desde las entidades .fr
    Migrate {
        #[command(subcommand)]
        action: MigrateAction,
    },
    /// Operaciones de base de datos (seeders)
    Db {
        #[command(subcommand)]
        action: DbAction,
    },
    /// Genera el bundle de documentación oficial desde specs/*.md hacia docs/
    Docs {
        #[arg(long, default_value = "specs")]
        specs_dir: PathBuf,
        #[arg(long, default_value = "docs")]
        out_dir: PathBuf,
    },
    /// Formatea un archivo .fr (o verifica formato con --check)
    Fmt {
        #[arg(default_value = "src/main.fr")]
        path: PathBuf,
        #[arg(long)]
        check: bool,
    },
    /// Transpila y ejecuta los bloques `test "..."` de un archivo .fr
    Test {
        #[arg(default_value = "src/main.fr")]
        path: PathBuf,
        #[arg(long)]
        offline: bool,
        #[arg(long)]
        runtime_path: Option<PathBuf>,
    },
    /// Genera Dockerfile multi-stage optimizado y .dockerignore
    Dockerize {
        #[arg(default_value = ".")]
        dir: PathBuf,
    },
}

#[derive(Subcommand)]
enum MigrateAction {
    /// Muestra las entidades, tablas, columnas y relaciones detectadas
    Status {
        #[arg(default_value = "src/main.fr")]
        path: PathBuf,
    },
    /// Imprime el SQL CREATE TABLE IF NOT EXISTS equivalente
    Sql {
        #[arg(default_value = "src/main.fr")]
        path: PathBuf,
    },
    /// Aplica migraciones pendientes registrándolas en _flowrust_migrations
    Up {
        #[arg(default_value = "src/main.fr")]
        path: PathBuf,
        #[arg(long)]
        database_url: Option<String>,
    },
    /// Revierte la última migración aplicada usando _flowrust_migrations
    Down {
        #[arg(default_value = "src/main.fr")]
        path: PathBuf,
        #[arg(long)]
        database_url: Option<String>,
    },
}

#[derive(Subcommand)]
enum DbAction {
    /// Ejecuta seeders (@seeder o fn seed) para poblar datos iniciales
    Seed {
        #[arg(default_value = "src/main.fr")]
        path: PathBuf,
        #[arg(long)]
        database_url: Option<String>,
        #[arg(long)]
        offline: bool,
        #[arg(long)]
        runtime_path: Option<PathBuf>,
    },
    /// Genera entidades .fr desde una base de datos existente (PostgreSQL, MySQL, SQLite)
    Pull {
        #[arg(long)]
        database_url: Option<String>,
        #[arg(long, default_value = "src/entities/models.fr")]
        out: PathBuf,
        #[arg(long)]
        tables: Option<String>,
    },
}

fn main() {
    let cli = Cli::parse();
    match cli.command {
        Commands::Status => {
            println!("{}", flowrust_compiler::compiler_status());
        }
        Commands::New { name, template } => cmd_new(&name, &template),
        Commands::Check { path } => cmd_check(&path),
        Commands::Build {
            path,
            offline,
            runtime_path,
        } => {
            let gen_dir = cmd_build(&path, offline, runtime_path.as_deref());
            println!("Build completado en '{}'.", gen_dir.display());
        }
        Commands::Run {
            path,
            offline,
            runtime_path,
            watch,
        } => {
            if watch {
                cmd_dev_watch(&path, offline, runtime_path.as_deref());
            } else {
                let gen_dir = cmd_build(&path, offline, runtime_path.as_deref());
                let mut cmd = build_cargo_run_command(&gen_dir, offline);
                let status = cmd.status().unwrap_or_else(|e| {
                    eprintln!("Error ejecutando cargo run: {e}");
                    process::exit(1);
                });
                if !status.success() {
                    process::exit(status.code().unwrap_or(1));
                }
            }
        }
        Commands::Dev {
            path,
            offline,
            runtime_path,
        } => cmd_dev_watch(&path, offline, runtime_path.as_deref()),
        Commands::Migrate { action } => match action {
            MigrateAction::Status { path } => {
                let src = read_source(&path);
                let program = flowrust_compiler::parse_source(&src).unwrap_or_else(|err| {
                    eprintln!("Error en '{}': {err}", path.display());
                    process::exit(1);
                });
                let plan = flowrust_compiler::codegen::generate_migration_plan(&program);
                if plan.is_empty() {
                    println!("No se encontraron entidades en '{}'.", path.display());
                } else {
                    for entry in plan {
                        println!(
                            "Entidad: {} -> tabla '{}' | columnas: [{}] | relaciones: [{}]",
                            entry.entity,
                            entry.table,
                            entry.columns.join(", "),
                            entry.relations.join(", ")
                        );
                    }
                }
            }
            MigrateAction::Sql { path } => {
                let src = read_source(&path);
                let program = flowrust_compiler::parse_source(&src).unwrap_or_else(|err| {
                    eprintln!("Error en '{}': {err}", path.display());
                    process::exit(1);
                });
                let sql = flowrust_compiler::codegen::generate_migration_sql(&program);
                print!("{sql}");
            }
            MigrateAction::Up { path, database_url } => {
                run_migrate(&path, database_url.as_deref(), true);
            }
            MigrateAction::Down { path, database_url } => {
                run_migrate(&path, database_url.as_deref(), false);
            }
        },
        Commands::Db { action } => match action {
            DbAction::Seed {
                path,
                database_url,
                offline,
                runtime_path,
            } => {
                run_db_seed(&path, database_url.as_deref(), offline, runtime_path.as_deref());
            }
            DbAction::Pull {
                database_url,
                out,
                tables,
            } => {
                run_db_pull(database_url.as_deref(), &out, tables.as_deref());
            }
        },
        Commands::Docs { specs_dir, out_dir } => cmd_docs(&specs_dir, &out_dir),
        Commands::Fmt { path, check } => cmd_fmt(&path, check),
        Commands::Test {
            path,
            offline,
            runtime_path,
        } => cmd_test(&path, offline, runtime_path.as_deref()),
        Commands::Dockerize { dir } => cmd_dockerize(&dir),
    }
}

fn run_db_seed(
    path: &Path,
    explicit_url: Option<&str>,
    offline: bool,
    explicit_runtime: Option<&Path>,
) {
    let gen_dir = cmd_build(path, offline, explicit_runtime);
    let mut cmd = build_cargo_run_command(&gen_dir, offline);
    cmd.arg("--").arg("--seed");
    if let Some(url) = explicit_url {
        cmd.env("DATABASE_URL", url);
    }
    let status = cmd.status().unwrap_or_else(|e| {
        eprintln!("Error ejecutando seeders: {e}");
        process::exit(1);
    });
    if !status.success() {
        process::exit(status.code().unwrap_or(1));
    }
}

fn cmd_new(name: &str, template: &str) {
    let root = Path::new(name);
    let src_dir = root.join("src");
    if let Err(err) = fs::create_dir_all(&src_dir) {
        eprintln!("No se pudo crear el directorio '{}': {err}", src_dir.display());
        process::exit(1);
    }

    let manifest = format!(
        "[project]\nname = {name:?}\nversion = \"0.1.0\"\nentry = \"src/main.fr\"\ndatabase_driver = \"sqlite\"\n"
    );
    if let Err(err) = fs::write(root.join("flowrust.toml"), manifest) {
        eprintln!("Error escribiendo flowrust.toml: {err}");
        process::exit(1);
    }

    if template == "vertical-slice" {
        scaffold_vertical_slice(root, name);
        println!("Proyecto Vertical Slice '{name}' creado en './{name}' (SQLite + .env + JWT + Scalar /docs).");
        return;
    }

    let starter = r#"# Proyecto inicial FlowRust

struct HealthDto {
    status: str
    service: str
}

@group("/api/v1")
mod health_routes {
    @get("/health")
    async fn health() -> Result[Json[HealthDto], ApiError] {
        return Ok(Json(HealthDto {
            status: "ok",
            service: "flowrust-api",
        }))
    }
}
"#;

    if let Err(err) = fs::write(src_dir.join("main.fr"), starter) {
        eprintln!("Error escribiendo src/main.fr: {err}");
        process::exit(1);
    }

    println!("Proyecto FlowRust '{name}' creado en './{name}'.");
}

fn scaffold_vertical_slice(root: &Path, name: &str) {
    let entities = root.join("src/entities");
    let shared = root.join("src/shared");
    let auth = root.join("src/features/auth");
    let auth_req = auth.join("requests");
    let auth_res = auth.join("responses");
    let items = root.join("src/features/items");
    let items_req = items.join("requests");
    let items_res = items.join("responses");
    for dir in [&entities, &shared, &auth_req, &auth_res, &items_req, &items_res] {
        let _ = fs::create_dir_all(dir);
    }

    let env_content = format!(
        "DATABASE_URL=sqlite://{name}.db?mode=rwc\nJWT_SECRET=change-this-dev-secret-in-production-32chars\nJWT_TTL_SECONDS=3600\nSERVER_ADDR=127.0.0.1:3000\nCORS_ORIGINS=http://localhost:3000\nRATE_LIMIT_MAX=100\nRATE_LIMIT_WINDOW_SECS=60\n"
    );
    let _ = fs::write(root.join(".env"), &env_content);
    let _ = fs::write(root.join(".env.example"), &env_content);

    let _ = fs::write(
        entities.join("models.fr"),
        r#"@table("users")
entity User {
    @primary_key
    id: int
    @unique
    email: str
    password_hash: str
    @has_many(entity = "Item")
    items: list[Item]
}

@table("items")
entity Item {
    @primary_key
    id: int
    title: str
    owner_id: int
    @belongs_to(entity = "User", from = "owner_id", to = "id")
    owner: Option[User]
}
"#,
    );

    let _ = fs::write(
        auth_req.join("register_request.fr"),
        r#"struct RegisterDto {
    @email
    email: str
    @min_len(8)
    password: str
}

validator RegisterValidator for RegisterDto {
    rule_for(email)
        .not_empty()
        .email()
        .with_message("Debe ingresar un correo electrónico válido")

    rule_for(password)
        .not_empty()
        .min_len(8)
        .with_message("La contraseña debe tener al menos 8 caracteres")
}
"#,
    );

    let _ = fs::write(
        auth_req.join("login_request.fr"),
        r#"struct LoginDto {
    @email
    email: str
    @not_empty
    password: str
}

validator LoginValidator for LoginDto {
    rule_for(email)
        .not_empty()
        .email()
        .with_message("Debe ingresar un correo electrónico válido")

    rule_for(password)
        .not_empty()
        .with_message("La contraseña es requerida")
}
"#,
    );

    let _ = fs::write(
        auth_res.join("auth_response.fr"),
        r#"struct AuthResponseDto {
    access_token: str
    token_type: str
}
"#,
    );

    let _ = fs::write(
        auth.join("register.fr"),
        r#"@group("/api/v1/auth")
mod auth_register_route {
    @post("/register")
    async fn register(
        State(ref state): State[AppState],
        ValidatedJson(dto): ValidatedJson[RegisterDto]
    ) -> Result[(StatusCode, Json[AuthResponseDto]), ApiError] {
        let hashed = hash_password(ref dto.password)?
        let model = UserActiveModel {
            email: Set(dto.email),
            password_hash: Set(hashed),
            ..Default.default()
        }
        let saved = model.insert(state.db.as_ref()).await?
        let token = issue_token(ref state.jwt, saved.id.to_string(), ["member".to_string()])?
        return Ok((StatusCode.CREATED, Json(AuthResponseDto {
            access_token: token,
            token_type: "Bearer".to_string(),
        })))
    }
}
"#,
    );

    let _ = fs::write(
        auth.join("login.fr"),
        r#"@group("/api/v1/auth")
mod auth_login_route {
    @post("/login")
    async fn login(
        State(ref state): State[AppState],
        ValidatedJson(dto): ValidatedJson[LoginDto]
    ) -> Result[Json[AuthResponseDto], ApiError] {
        let found = User.find()
            .filter(UserColumn.Email.eq(dto.email))
            .one(state.db.as_ref())
            .await?

        if found.is_none() {
            return Err(ApiError.unauthorized("Invalid credentials"))
        }
        let user = found.unwrap()
        let ok = verify_password(ref dto.password, ref user.password_hash)?
        if not ok {
            return Err(ApiError.unauthorized("Invalid credentials"))
        }
        let token = issue_token(ref state.jwt, user.id.to_string(), ["member".to_string()])?
        return Ok(Json(AuthResponseDto {
            access_token: token,
            token_type: "Bearer".to_string(),
        }))
    }
}
"#,
    );

    let _ = fs::write(
        items_req.join("create_item_request.fr"),
        r#"struct CreateItemDto {
    @min_len(3)
    title: str
}

validator CreateItemValidator for CreateItemDto {
    rule_for(title)
        .not_empty()
        .min_len(3)
        .with_message("El título debe tener al menos 3 caracteres")
}
"#,
    );

    let _ = fs::write(
        items_res.join("item_response.fr"),
        r#"struct ItemResponseDto {
    id: int
    title: str
    owner_id: int
}
"#,
    );

    let _ = fs::write(
        shared.join("item_mapper.fr"),
        r#"fn to_item_response(item: ItemModel) -> ItemResponseDto {
    return ItemResponseDto {
        id: item.id,
        title: item.title,
        owner_id: item.owner_id,
    }
}
"#,
    );

    let _ = fs::write(
        items.join("create_item.fr"),
        r#"@group("/api/v1/items")
mod create_item_route {
    @post("/")
    @require_role("member")
    async fn create_item(
        auth: AuthUser,
        State(ref state): State[AppState],
        ValidatedJson(dto): ValidatedJson[CreateItemDto]
    ) -> Result[(StatusCode, Json[ItemResponseDto]), ApiError] {
        let model = ItemActiveModel {
            title: Set(dto.title),
            owner_id: Set(auth.user_id()?),
            ..Default.default()
        }
        let saved = model.insert(state.db.as_ref()).await?
        return Ok((StatusCode.CREATED, Json(to_item_response(saved))))
    }
}
"#,
    );

    let _ = fs::write(
        root.join("src/main.fr"),
        r#"import "entities/models.fr"
import "features/auth/responses/auth_response.fr"
import "features/auth/requests/register_request.fr"
import "features/auth/requests/login_request.fr"
import "features/auth/register.fr"
import "features/auth/login.fr"
import "features/items/responses/item_response.fr"
import "shared/item_mapper.fr"
import "features/items/requests/create_item_request.fr"
import "features/items/create_item.fr"

test "create item dto validates min length" {
    let bad = CreateItemDto { title: "ab".to_string() }
    assert(bad.validate().is_err())
}
"#,
    );
}

fn cmd_check(path: &Path) {
    let program = flowrust_compiler::loader::load_program_from_file(path).unwrap_or_else(|err| {
        eprintln!("Error en '{}': {err}", path.display());
        process::exit(1);
    });
    if let Err(diags) = flowrust_compiler::typecheck::check_program(&program) {
        for d in diags {
            eprintln!("{d}");
        }
        process::exit(1);
    }
    match flowrust_compiler::codegen::generate_rust(&program) {
        Ok(rust) => {
            let lines = rust.lines().count();
            println!(
                "OK: '{}' verificado (sintaxis + semántica) y listo para codegen ({lines} líneas Rust).",
                path.display()
            );
        }
        Err(err) => {
            eprintln!("Error en '{}': {err}", path.display());
            process::exit(1);
        }
    }
}

fn transpile_to_dir(
    path: &Path,
    explicit_runtime: Option<&Path>,
) -> (PathBuf, flowrust_compiler::source_map::SourceMap) {
    let program = flowrust_compiler::loader::load_program_from_file(path).unwrap_or_else(|err| {
        eprintln!("Error en '{}': {err}", path.display());
        process::exit(1);
    });

    if let Err(diags) = flowrust_compiler::typecheck::check_program(&program) {
        for d in diags {
            eprintln!("{d}");
        }
        process::exit(1);
    }

    let abs_path = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let project_root = abs_path
        .parent()
        .and_then(|p| if p.ends_with("src") { p.parent() } else { Some(p) })
        .unwrap_or_else(|| Path::new("."));

    let (db_feature, codegen_cfg) = read_manifest_options(project_root);
    let extra_deps = read_extra_dependencies(project_root);
    let extra_deps_block = if extra_deps.is_empty() {
        String::new()
    } else {
        format!("\n{}", extra_deps.join("\n"))
    };

    let rust_code = flowrust_compiler::codegen::generate_executable_rust_with_config(
        &program,
        &codegen_cfg,
    )
    .unwrap_or_else(|err| {
        eprintln!("Error generando código Rust: {err}");
        process::exit(1);
    });
    let source_map = flowrust_compiler::source_map::SourceMap::build(&program, &rust_code);

    let gen_dir = project_root.join(".flowrust").join("generated");
    let gen_src = gen_dir.join("src");
    if let Err(err) = fs::create_dir_all(&gen_src) {
        eprintln!("No se pudo crear '{}': {err}", gen_src.display());
        process::exit(1);
    }

    let pkg_name = project_root
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("flowrust-app")
        .replace('_', "-");

    let rt_features = if codegen_cfg.enable_redis_realtime {
        ", features = [\"redis-pubsub\"]"
    } else {
        ""
    };
    let runtime_dep = match resolve_runtime_path(explicit_runtime, project_root) {
        Some(rt_path) => format!(
            "flowrust-runtime = {{ path = {:?}{rt_features} }}",
            rt_path.to_string_lossy().replace('\\', "/")
        ),
        None => {
            if codegen_cfg.enable_redis_realtime {
                "flowrust-runtime = { version = \"0.1.8\", features = [\"redis-pubsub\"] }".to_string()
            } else {
                "flowrust-runtime = \"0.1.8\"".to_string()
            }
        }
    };

    let cargo_toml = format!(
        r#"[package]
name = "{pkg_name}-generated"
version = "0.1.0"
edition = "2024"

[workspace]

[dependencies]
{runtime_dep}
axum = {{ version = "0.8", features = ["macros"] }}
tokio = {{ version = "1", features = ["full"] }}
serde = {{ version = "1", features = ["derive"] }}
sea-orm = {{ version = "1.1", features = [{db_feature:?}, "runtime-tokio-rustls", "macros"] }}{extra_deps_block}
"#
    );

    if let Err(err) = fs::write(gen_dir.join("Cargo.toml"), cargo_toml) {
        eprintln!("Error escribiendo Cargo.toml generado: {err}");
        process::exit(1);
    }
    if let Err(err) = fs::write(gen_src.join("main.rs"), rust_code) {
        eprintln!("Error escribiendo src/main.rs generado: {err}");
        process::exit(1);
    }

    (gen_dir, source_map)
}

fn cmd_build(path: &Path, offline: bool, explicit_runtime: Option<&Path>) -> PathBuf {
    let (gen_dir, source_map) = transpile_to_dir(path, explicit_runtime);

    let mut cmd = Command::new("cargo");
    cmd.arg("build")
        .arg("--message-format=json")
        .current_dir(&gen_dir);
    if offline {
        cmd.arg("--offline");
    }

    let output = cmd.output().unwrap_or_else(|e| {
        eprintln!("Error invocando cargo build: {e}");
        process::exit(1);
    });

    if !output.status.success() {
        let stdout = String::from_utf8_lossy(&output.stdout);
        let fr_str = path.display().to_string();
        let mapped = flowrust_compiler::source_map::translate_cargo_json_errors(
            &stdout,
            &source_map,
            &fr_str,
        );
        if mapped.is_empty() {
            eprintln!("{}", String::from_utf8_lossy(&output.stderr));
        } else {
            for msg in mapped {
                eprintln!("{msg}");
            }
        }
        process::exit(output.status.code().unwrap_or(1));
    }

    gen_dir
}

fn cmd_test(path: &Path, offline: bool, explicit_runtime: Option<&Path>) {
    let (gen_dir, _) = transpile_to_dir(path, explicit_runtime);

    let mut cmd = Command::new("cargo");
    cmd.arg("test").current_dir(&gen_dir);
    if offline {
        cmd.arg("--offline");
    }

    let status = cmd.status().unwrap_or_else(|e| {
        eprintln!("Error invocando cargo test: {e}");
        process::exit(1);
    });

    if !status.success() {
        process::exit(status.code().unwrap_or(1));
    }
}

fn cmd_docs(specs_dir: &Path, out_dir: &Path) {
    let entries = fs::read_dir(specs_dir).unwrap_or_else(|err| {
        eprintln!("No se pudo leer '{}': {err}", specs_dir.display());
        process::exit(1);
    });

    let mut md_files: Vec<PathBuf> = entries
        .filter_map(|e| e.ok().map(|ent| ent.path()))
        .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("md"))
        .collect();
    md_files.sort();

    if let Err(err) = fs::create_dir_all(out_dir) {
        eprintln!("No se pudo crear '{}': {err}", out_dir.display());
        process::exit(1);
    }

    let mut json_items = Vec::new();
    let mut specs_meta: Vec<(String, String, String)> = Vec::new();
    for file in &md_files {
        let content = read_source(file);
        let slug = file
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("spec")
            .to_string();
        let title = content
            .lines()
            .find(|l| l.starts_with("# "))
            .map(|l| l.trim_start_matches("# ").trim().to_string())
            .unwrap_or_else(|| slug.clone());

        json_items.push(format!(
            "  {{\"slug\": {}, \"title\": {}, \"content\": {}}}",
            json_escape(&slug),
            json_escape(&title),
            json_escape(&content)
        ));
        specs_meta.push((slug, title, content));
    }

    let bundle = format!("window.FLOWRUST_SPECS = [\n{}\n];\n", json_items.join(",\n"));
    let out_file = out_dir.join("specs-data.js");
    if let Err(err) = fs::write(&out_file, bundle) {
        eprintln!("Error escribiendo '{}': {err}", out_file.display());
        process::exit(1);
    }

    let llms_txt = build_llms_txt(&specs_meta);
    let llms_file = out_dir.join("llms.txt");
    if let Err(err) = fs::write(&llms_file, &llms_txt) {
        eprintln!("Error escribiendo '{}': {err}", llms_file.display());
        process::exit(1);
    }

    let llms_full_txt = build_llms_full_txt(&llms_txt, &specs_meta);
    let llms_full_file = out_dir.join("llms-full.txt");
    if let Err(err) = fs::write(&llms_full_file, llms_full_txt) {
        eprintln!("Error escribiendo '{}': {err}", llms_full_file.display());
        process::exit(1);
    }

    println!(
        "Documentación sincronizada: {} especificaciones -> '{}', '{}' y '{}'.",
        md_files.len(),
        out_file.display(),
        llms_file.display(),
        llms_full_file.display()
    );
}

fn build_llms_txt(specs: &[(String, String, String)]) -> String {
    let mut out = String::new();
    out.push_str("# FlowRust\n\n");
    out.push_str("> Lenguaje y framework web expresivo con sintaxis de bloques `{ }` sin `;` obligatorio que transpila a Rust nativo sobre Axum, SeaORM, Tokio, Mediator, FluentValidation, JWT y Argon2.\n\n");

    out.push_str("## Documentación para Modelos (Archivos Planos)\n");
    out.push_str("- [index.html](./index.html): Landing page interactiva con comparador `.fr` → Rust y mapeo de tipos.\n");
    out.push_str("- [docs.html](./docs.html): Visor web de todas las especificaciones oficiales.\n");
    out.push_str("- [llms-full.txt](./llms-full.txt): Documentación completa concatenada (todas las especificaciones `specs/*.md` en un solo archivo de texto).\n\n");

    out.push_str("## Arquitectura Interna del Framework (Cómo Funciona Cada Crate)\n\n");
    out.push_str("### 1. `crates/flowrust-compiler` (Compilador `.fr` → Rust)\n");
    out.push_str("- `lexer.rs`: Tokeniza palabras clave (`entity`, `struct`, `enum`, `interface`, `impl`, `mod`, `validator`, `fn`, `async`, `match`, `test`), `f\"...\"`, atributos `@...` y supresión de saltos de línea dentro de `()` / `[]`.\n");
    out.push_str("- `ast.rs`: Define `Program`, `Item` (`Entity`, `Struct`, `Enum`, `Interface`, `Impl`, `Mod`, `Validator`, `Function`, `Test`), expresiones y sentencias.\n");
    out.push_str("- `parser.rs`: Parser descendente recursivo + Pratt parser para expresiones, encadenamiento multilínea y bloques `validator ... for ...` (`rule_for`, `when`, `unless`).\n");
    out.push_str("- `loader.rs`: Resuelve recursivamente `import \"ruta.fr\"` relativos con detección de ciclos, `LoadedProject` y `load_project_with_overrides` (buffers en memoria).\n");
    out.push_str("- `typecheck.rs`: Validación semántica previa a `rustc` (tipos duplicados, relaciones `@has_many`/`@belongs_to`, colisiones de rutas HTTP, `@require_role` sin `AuthUser`, `validator`, y chequeo profundo de `let`, `return`, campos, aridad, `if`/`not` y `match` exhaustivo).\n");
    out.push_str("- `formatter.rs`: `format_source` y `organize_and_format_source` (ordena y deduplica `import`s y formatea bloques a 4 espacios).\n");
    out.push_str("- `codegen.rs`: Transpila AST a Rust idiomático (`SeaORM`, `FluentValidator`, `axum::Router`, `Mediator`, `AppConfig`, `RateLimiter`, `health_router`, `openapi_router`, `#[cfg(test)]`), con `CodegenConfig` (inyección de `jobs`/`realtime`), coerción automática de literales `str` y listas `[\"member\"]`, auto-`.as_ref()` en `self.db`/`state.db`, helpers ORM (`get_or_404`, `find_with_<rel>`, `<rel>(db)`), tareas `@cron` y `@seeder` (`--seed`).\n");
    out.push_str("- `openapi.rs`: Genera especificación `OpenAPI 3.1` desde el AST (`paths`, `components.schemas`, `bearerAuth`).\n");
    out.push_str("- `source_map.rs`: Mapea líneas Rust generadas a líneas originales `.fr` para traducir errores de `rustc --message-format=json`.\n\n");

    out.push_str("### 2. `crates/flowrust-runtime` (Runtime y Primitivas)\n");
    out.push_str("- `error.rs`: `ApiError` unificado (`{ codigo, mensaje, detalles }`), `ValidationFailure`, mapeo automático de `sea_orm::DbErr` (incluyendo `409 Conflict` en restricciones únicas) y registro de errores internos.\n");
    out.push_str("- `validation.rs`: Trait `Validatable` y extractor `ValidatedJson<T>` (`400` JSON inválido, `422` validación fallida).\n");
    out.push_str("- `fluent_validation.rs`: `FluentValidator`, `ValidationResult`, `FluentField` y `RuleBuilder` con reglas encadenables (`.not_empty()`, `.min_len()`, `.max_len()`, `.email()`, `.inclusive_between()`, `.must()`, `.when()`, `.unless()`, `.with_message()`).\n");
    out.push_str("- `mediator.rs`: `Command`, `Query`, `CommandHandler`, `QueryHandler` y `Mediator` (`send` / `query`).\n");
    out.push_str("- `security.rs`: `JwtConfig`, `Claims`, `issue_token`, `verify_token`, extractor `AuthUser`, `require_role`, `require_any_role`, `hash_password` y `verify_password` (Argon2id).\n");
    out.push_str("- `config.rs`: `AppConfig::from_env()` / `from_env_or_dev()` con carga automática de `.env`, incluyendo `REDIS_URL` y `REALTIME_CHANNEL`.\n");
    out.push_str("- `middleware.rs`: `RateLimiter`, `rate_limit_middleware` (`429`), `build_cors_layer`.\n");
    out.push_str("- `db.rs` & `pagination.rs`: `run_in_tx` (transacciones con rollback automático), `Migrator` (`_flowrust_migrations`), `PageQuery`, `Page<T>`, `paginate_select`.\n");
    out.push_str("- `observability.rs` & `openapi.rs`: `request_logging_middleware`, `health_router` (`/health/live`, `/health/ready`) y `openapi_router` (`/openapi.json`, `/docs` con Scalar UI, `/swagger` con Swagger UI).\n");
    out.push_str("- `jobs.rs`, `cron.rs`, `realtime.rs`, `uploads.rs`, `ws.rs`: `JobQueue`, `DatabaseJobStore` (`_flowrust_jobs` con reintentos), `spawn_cron_task` / `cron_matches` (`@cron`), `SseChannel`, `UploadConfig`/`parse_multipart_parts`, `RealtimeHub`, `RealtimeBackend` y `RedisRealtimeBackend` (`--features redis-pubsub` + `start_listener()`).\n\n");

    out.push_str("### 3. `crates/flowrust-cli` (CLI `flowrust`)\n");
    out.push_str("- `new <nombre> [--template basic|vertical-slice]`: Crea proyecto base o Vertical Slice (`shared/`, `requests/`, `responses/`, FluentValidation, `.env`, JWT, Scalar).\n");
    out.push_str("- `check [PATH]`: Carga `import`s, valida sintaxis y ejecuta `typecheck`.\n");
    out.push_str("- `build [PATH]`: Transpila a `.flowrust/generated/` y compila con `cargo build` + Source Maps.\n");
    out.push_str("- `run [PATH] [--watch]` y `dev [PATH]`: Ejecuta desde la raíz del proyecto (para `.env` y SQLite); con `dev` / `--watch` recarga automáticamente al guardar cambios en `.fr`.\n");
    out.push_str("- `fmt [PATH] [--check]`: Formatea y reorganiza `import`s.\n");
    out.push_str("- `test [PATH]`: Compila y ejecuta bloques `test \"...\" { ... }`.\n");
    out.push_str("- `migrate status|sql|up|down`: Gestiona migraciones SeaORM.\n");
    out.push_str("- `db seed [PATH] [--database-url ...]`: Ejecuta funciones `@seeder` para poblar datos iniciales.\n");
    out.push_str("- `db pull [--database-url ...] [--out src/entities/models.fr] [--tables ...]`: Introspección de PostgreSQL, MySQL o SQLite para generar entidades `.fr` desde una base de datos existente.\n");
    out.push_str("- `dockerize`: Genera `Dockerfile` multi-stage y `.dockerignore`.\n");
    out.push_str("- `docs`: Sincroniza `specs/*.md` hacia `docs/specs-data.js`, `docs/llms.txt` y `docs/llms-full.txt`.\n\n");

    out.push_str("### 4. `crates/flowrust-lsp` y `editors/vscode/`\n");
    out.push_str("- Servidor LSP sobre `stdio` (JSON-RPC 2.0) con soporte multi-archivo (`flowrust.toml` + `import`s), diagnósticos en vivo, autocompletado contextual (`dto.` / `Note.`), *Signature Help* (`(` / `,`), *Inlay Hints* (`let x = ...`), hover, formateo (`textDocument/formatting`), *Go-to-Definition* (`F12`) y *Rename* (`F2`).\n");
    out.push_str("- Extensión VS Code (`v0.3.2`) sin dependencias `npm` en runtime (`.vscodeignore` para `.vsix`), comando `FlowRust: Restart LSP Server`, icono `.fr`, gramática TextMate y proveedores LSP completos.\n\n");

    out.push_str("## Especificaciones Oficiales (`specs/*.md`)\n");
    for (slug, title, _) in specs {
        out.push_str(&format!("- **{title}** (`specs/{slug}.md`)\n"));
    }
    out.push('\n');

    out.push_str("## Ejemplos Completos de Cada Tipo de Código en FlowRust\n\n");

    out.push_str("### 1. Sintaxis Base, Tipos, `f\"...\"`, `ref`/`mut` y Acceso Estático con `.`\n");
    out.push_str("```flowrust\n# Tipos estándar: long/int (i64), double/float (f64), string/str (String), bool, byte (u8), void (()), List[T] (Vec<T>), Dictionary[K, V] (HashMap<K, V>), DateTime, Guid\n# Bloques { } sin ';' obligatorio; retornos con ':' o '->'; operadores: and, or, not; acceso estático con '.'\nfn saludar(nombre: string, mut intentos: long): Result[string, ApiError] {\n    let etiquetas = [\"api\", \"rust\"]\n    let primera = etiquetas[0]\n    if intentos < 1 or nombre.trim() == \"\" {\n        return Err(ApiError.bad_request(f\"Parámetro inválido: {primera}\"))\n    }\n    intentos = intentos + 1\n    return Ok(f\"Hola {nombre}, intento #{intentos}\")\n}\n```\n\n");

    out.push_str("### 2. Entidades SeaORM (`entity`), Relaciones y CRUD\n");
    out.push_str("```flowrust\n@table(\"users\")\nentity User {\n    @primary_key\n    id: long\n    @unique\n    email: string\n    password_hash: string\n    @has_many(entity = \"Note\")\n    notes: List[Note]\n}\n\n@table(\"notes\")\nentity Note {\n    @primary_key\n    id: long\n    title: string\n    @default(false)\n    archived: bool\n    owner_id: long\n    @belongs_to(entity = \"User\", from = \"owner_id\", to = \"id\")\n    owner: Option[User]\n}\n\nasync fn crear_y_buscar(db: Arc[DatabaseConnection], uid: long, titulo: string): Result[NoteModel, ApiError] {\n    let nuevo = NoteActiveModel {\n        title: titulo,\n        archived: false,\n        owner_id: uid,\n    }\n    let guardado = nuevo.insert(db).await?\n    let _actual = Note.get_or_404(db, guardado.id).await?\n    return Ok(guardado)\n}\n```\n\n");

    out.push_str("### 3. DTOs Declarativos y Validación Manual (`fn validate`)\n");
    out.push_str("```flowrust\nstruct ProfileDto {\n    @email\n    email: string\n    @min_len(3)\n    @max_len(40)\n    username: string\n    @range(18, 120)\n    age: long\n}\n\nimpl ProfileDto {\n    fn validate(ref self): Result[(), ApiError] {\n        if self.username.trim() == \"admin\" {\n            return Err(ApiError.validation(\"username\", \"Nombre reservado\"))\n        }\n        return Ok(())\n    }\n}\n```\n\n");

    out.push_str("### 4. FluentValidation Nativo (`validator ... for ...`)\n");
    out.push_str("```flowrust\nstruct UpdateNoteDto {\n    @min_len(3)\n    @max_len(120)\n    title: string\n    @not_empty\n    content: string\n    archived: bool\n}\n\nvalidator UpdateNoteValidator for UpdateNoteDto {\n    rule_for(title)\n        .not_empty()\n        .min_len(3)\n        .max_len(120)\n        .with_message(\"El título debe tener entre 3 y 120 caracteres\")\n\n    rule_for(content)\n        .not_empty()\n        .must(|c| not c.contains(\"spam\"), \"No se permite contenido spam\")\n\n    when(self.archived) {\n        rule_for(content)\n            .min_len(10)\n            .with_message(\"Las notas archivadas requieren al menos 10 caracteres\")\n    }\n}\n```\n\n");

    out.push_str("### 5. Interfaces (`interface`) e Implementaciones (`impl`)\n");
    out.push_str("```flowrust\ninterface ClockService {\n    async fn now_iso(ref self): string\n}\n\nstruct SystemClock {}\n\nimpl ClockService for SystemClock {\n    async fn now_iso(ref self): string {\n        return \"2026-12-03T00:00:00Z\"\n    }\n}\n```\n\n");

    out.push_str("### 6. CQRS con Mediator (`Command`, `Query`, `CommandHandler`, `QueryHandler`)\n");
    out.push_str("```flowrust\nstruct CreateNoteCmd {\n    title: string\n    owner_id: long\n}\n\nimpl Command for CreateNoteCmd {\n    type Response = NoteResponseDto\n}\n\nstruct CreateNoteHandler {\n    db: Arc[DatabaseConnection]\n}\n\nimpl CommandHandler[CreateNoteCmd] for CreateNoteHandler {\n    async fn handle(ref self, cmd: CreateNoteCmd): Result[NoteResponseDto, ApiError] {\n        let model = NoteActiveModel { title: cmd.title, archived: false, owner_id: cmd.owner_id }\n        let saved = model.insert(self.db).await?\n        return Ok(NoteResponseDto { id: saved.id, title: saved.title, archived: saved.archived, owner_id: saved.owner_id })\n    }\n}\n\nstruct ListNotesQuery {\n    owner_id: long\n    page: PageQuery\n}\n\nimpl Query for ListNotesQuery {\n    type Response = Page[NoteResponseDto]\n}\n```\n\n");

    out.push_str("### 7. Rutas HTTP (`@group`, `@get`, `@post`, `@patch`, `@delete`) y Extractores\n");
    out.push_str("```flowrust\n@group(\"/api/v1/notes\")\nmod notes_routes {\n    @post(\"/\")\n    @require_role(\"member\")\n    async fn create_note(\n        auth: AuthUser,\n        state: AppState,\n        dto: Validated[CreateNoteDto]\n    ): ApiCreated[NoteResponseDto] {\n        let res = state.mediator.send(CreateNoteCmd { title: dto.title, owner_id: auth.user_id()? }).await?\n        return created(res)\n    }\n\n    @get(\"/\")\n    @require_role(\"member\")\n    async fn list_notes(\n        auth: AuthUser,\n        state: AppState,\n        page: Query[PageQuery]\n    ): ApiResult[Page[NoteResponseDto]] {\n        let res = state.mediator.query(ListNotesQuery { owner_id: auth.user_id()?, page: page }).await?\n        return ok(res)\n    }\n\n    @delete(\"/{id}\")\n    @require_role(\"admin\", \"member\")\n    async fn delete_note(auth: AuthUser, state: AppState, id: Path[long]): Result[StatusCode, ApiError] {\n        let _note = Note.get_or_404(state.db, id).await?\n        Note.delete_by_id(id).exec(state.db).await?\n        return no_content()\n    }\n}\n```\n\n");

    out.push_str("### 8. Seguridad JWT + Argon2 (`/register` y `/login`)\n");
    out.push_str("```flowrust\n@group(\"/api/v1/auth\")\nmod auth_routes {\n    @post(\"/register\")\n    async fn register(state: AppState, dto: Validated[RegisterDto]): ApiCreated[AuthResponseDto] {\n        let hashed = hash_password(ref dto.password)?\n        let saved = UserActiveModel { email: dto.email, password_hash: hashed }.insert(state.db).await?\n        let token = issue_token(ref state.jwt, saved.id.to_string(), [\"member\".to_string()])?\n        return created(AuthResponseDto { access_token: token, token_type: \"Bearer\" })\n    }\n\n    @post(\"/login\")\n    async fn login(state: AppState, dto: Validated[LoginDto]): ApiResult[AuthResponseDto] {\n        let user = User.find().filter(UserColumn.Email.eq(dto.email)).one(state.db).await?.ok_or_else(|| ApiError.unauthorized(\"Invalid credentials\"))?\n        let is_valid = verify_password(ref dto.password, ref user.password_hash)?\n        if not is_valid {\n            return Err(ApiError.unauthorized(\"Invalid credentials\"))\n        }\n        let token = issue_token(ref state.jwt, user.id.to_string(), [\"member\".to_string()])?\n        return ok(AuthResponseDto { access_token: token, token_type: \"Bearer\" })\n    }\n}\n```\n\n");

    out.push_str("### 9. `enum`, `match`, Listas e `import` Multi-archivo\n");
    out.push_str("```flowrust\nimport \"entities/models.fr\"\nimport \"features/notes/responses/note_response.fr\"\n\nenum TaskPriority {\n    Low,\n    Medium,\n    High,\n}\n\nfn priority_label(p: TaskPriority): string {\n    let labels = [\"baja\", \"media\", \"alta\"]\n    match p {\n        TaskPriority.Low => return labels[0]\n        TaskPriority.Medium => return labels[1]\n        TaskPriority.High => return labels[2]\n    }\n}\n```\n\n");

    out.push_str("### 10. Paginación (`Page[T]`) y Transacciones (`run_in_tx`)\n");
    out.push_str("```flowrust\nasync fn listar_paginado(db: Arc[DatabaseConnection], uid: long, q: PageQuery): Result[Page[NoteResponseDto], ApiError] {\n    let select = Note.find().filter(NoteColumn.OwnerId.eq(uid))\n    let page = paginate_select(select, db, ref q).await?\n    return Ok(page.map(|n| to_note_response(n)))\n}\n\nasync fn crear_en_transaccion(db: ref DatabaseConnection, uid: long, titulo: string): Result[NoteModel, ApiError] {\n    return run_in_tx(db, |tx| Box.pin(async move {\n        let n = NoteActiveModel { title: titulo, archived: false, owner_id: uid }.insert(tx).await?\n        return Ok(n)\n    })).await\n}\n```\n\n");

    out.push_str("### 11. Testing Nativo (`test \"...\" { ... }`)\n");
    out.push_str("```flowrust\ntest \"el validador rechaza datos inválidos\" {\n    let dto = RegisterDto { email: \"mal\", password: \"123\" }\n    assert(dto.validate().is_err())\n    assert_eq(dto.email, \"mal\")\n}\n```\n\n");

    out.push_str("### 12. Background Jobs, SSE, Multipart Uploads y Salas Tiempo Real (Runtime)\n");
    out.push_str("- `JobQueue::new(buffer)`: ejecuta tareas en segundo plano (`enqueue`, `enqueue_fn`).\n");
    out.push_str("- `SseChannel::channel(buffer)`: streaming Server-Sent Events sobre Axum (`Sse`).\n");
    out.push_str("- `UploadConfig` + `parse_multipart_parts`: validación de tamaño máximo y tipos MIME.\n");
    out.push_str("- `RealtimeHub`: pub/sub de salas en tiempo real sobre `tokio::sync::broadcast`.\n\n");

    out.push_str("### 13. Estructura Recomendada: Vertical Slice (`flowrust new api --template vertical-slice`)\n");
    out.push_str("```text\nsrc/\n├── main.fr\n├── entities/models.fr\n├── shared/note_mapper.fr\n└── features/\n    ├── auth/\n    │   ├── requests/{register_request.fr, login_request.fr}\n    │   ├── responses/auth_response.fr\n    │   ├── register.fr\n    │   └── login.fr\n    └── notes/\n        ├── requests/{create_note_request.fr, update_note_request.fr}\n        ├── responses/note_response.fr\n        └── {create_note.fr, list_notes.fr, update_note.fr, delete_note.fr}\n```\n\n");

    out.push_str("### 14. Endpoints Integrados Automáticamente en Toda App Generada\n");
    out.push_str("- `GET /docs`: Referencia interactiva **Scalar UI**.\n");
    out.push_str("- `GET /swagger`: **Swagger UI**.\n");
    out.push_str("- `GET /openapi.json`: Esquema **OpenAPI 3.1** generado desde el AST.\n");
    out.push_str("- `GET /health/live` y `GET /health/ready` (con `db.ping()`).\n\n");

    out.push_str("### 15. Ergonomía `.fr` (Coerción `str`, Auto-`.as_ref()` y `*ActiveModel` Simplificado)\n");
    out.push_str("```flowrust\nstruct CreateNoteDto {\n    title: str\n    content: str\n}\n\nfn saludo_por_defecto() -> str {\n    let etiqueta: str = \"general\"\n    return \"Nota creada\"\n}\n\nasync fn guardar_nota_ergonomica(ref self, dto: CreateNoteDto, uid: int) -> Result[NoteModel, ApiError] {\n    # Sin Set(...), sin ..Default.default(), sin .as_ref() y sin .to_string()\n    let model = NoteActiveModel {\n        title: dto.title,\n        content: dto.content,\n        archived: false,\n        owner_id: uid,\n    }\n    let saved = model.insert(self.db).await?\n    return Ok(saved)\n}\n```\n\n");

    out.push_str("### 16. Jobs Persistentes (`DatabaseJobStore`) y Tiempo Real Distribuido con Redis (`flowrust.toml` + `AppState`)\n");
    out.push_str("```toml\n# flowrust.toml\n[project]\nname = \"mi_api_cloud\"\nversion = \"0.1.0\"\nentry = \"src/main.fr\"\ndatabase_driver = \"postgres\"\njobs_backend = \"database\"\nrealtime_backend = \"redis\"\n```\n\n");
    out.push_str("```dotenv\n# .env\nDATABASE_URL=postgres://flowrust:flowrust_dev_password@localhost:5432/flowrust_test\nREDIS_URL=redis://127.0.0.1:6379\nREALTIME_CHANNEL=flowrust:realtime\n```\n\n");
    out.push_str("```flowrust\n@group(\"/api/v1/events\")\nmod events_routes {\n    @post(\"/notify\")\n    async fn notify_and_enqueue(State(ref state): State[AppState]) -> Result[StatusCode, ApiError] {\n        let _job_id = state.jobs.enqueue(\"send_welcome_email\", \"{\\\"user\\\":1}\", 3).await?\n        let msg = RealtimeMessage { room: \"notes:1\", sender: \"api\", payload: \"updated\" }\n        let _ = state.realtime.publish_async(msg).await?\n        return Ok(StatusCode.ACCEPTED)\n    }\n}\n```\n\n");

    out.push_str("### 17. CI/CD, Contenedores y Distribución (`.github/workflows/`)\n");
    out.push_str("```yaml\n# .github/workflows/ci.yml: cargo check --workspace, --features redis-pubsub, cargo test --workspace,\n# flowrust check/test sobre ejemplos y migraciones live en PostgreSQL 16 y MySQL 8.\n# .github/workflows/release.yml (tags v*): compila binarios Linux/Windows/macOS y empaqueta editors/vscode (.vsix).\n```\n\n");

    out.push_str("### 18. Uso de Cualquier Crate de Rust (`flowrust.toml` `[dependencies]` + `use`)\n");
    out.push_str("```toml\n# flowrust.toml\n[project]\nname = \"mi_api\"\nversion = \"0.1.0\"\nentry = \"src/main.fr\"\ndatabase_driver = \"sqlite\"\n\n[dependencies]\nreqwest = { version = \"0.12\", features = [\"json\"] }\nchrono = { version = \"0.4\", features = [\"serde\"] }\n```\n\n");
    out.push_str("```flowrust\nuse reqwest.Client\nuse chrono.Utc\n\nasync fn consultar_externo() -> Result[str, ApiError] {\n    let now = Utc.now().to_rfc3339()\n    let _client = Client.new()\n    return Ok(f\"Listo en {now}\")\n}\n```\n\n");

    out.push_str("### 19. Sintaxis Moderna, Tipos Estándar y Extractores Cortos\n");
    out.push_str("```flowrust\n# Retornos con ':' (alternativa a '->') y tipos estándar: string, long, double, decimal, byte, void, List[T], Dictionary[K, V], DateTime, Guid\nstruct ProductDto {\n    id: Guid\n    name: string\n    price: double\n    tags: List[string]\n    attrs: Dictionary[string, string]\n    created_at: DateTime\n}\n\n@group(\"/api/v1/notes\")\nmod modern_notes {\n    @get(\"/{id}\")\n    async fn get_note(state: AppState, id: Path[long]): ApiResult[NoteResponseDto] {\n        let note = Note.get_or_404(state.db, id).await?\n        return ok(to_note_response(note))\n    }\n\n    @post(\"/\")\n    async fn create_note(state: AppState, dto: Validated[CreateNoteDto]): ApiCreated[NoteResponseDto] {\n        let model = NoteActiveModel { title: dto.title, content: dto.content, archived: false, owner_id: 1 }\n        let saved = model.insert(state.db).await?\n        return created(to_note_response(saved))\n    }\n}\n```\n\n");

    out.push_str("### 20. Coerción de Listas (`[\"member\"]`), Relaciones ORM (`find_with_*`), `@cron` y `@seeder`\n");
    out.push_str("```flowrust\n@cron(\"*/5 * * * *\")\nasync fn cleanup_expired(state: AppState): void {\n    # Tarea periódica en segundo plano integrada en el arranque\n}\n\n@seeder\nasync fn seed_admin(state: AppState): void {\n    # Ejecutar con: flowrust db seed src/main.fr\n    let hashed = hash_password(\"secret123\")?\n    let _user = UserActiveModel { email: \"admin@flowrust.dev\", password_hash: hashed }.insert(state.db).await?\n}\n\nasync fn relaciones_y_jwt(state: AppState, id: long): Result[string, ApiError] {\n    let pair = Note.find_with_owner(state.db, id).await?\n    let note = Note.get_or_404(state.db, id).await?\n    let _owner = note.owner(state.db).await?\n    let token = issue_token(ref state.jwt, id.to_string(), [\"member\"])?\n    return Ok(token)\n}\n```\n\n");

    out.push_str("### 21. Compatibilidad MySQL de Producción (`mysql_mode`), `PageQuery` (hasta 200) y Filtros con `Condition` (v0.1.6)\n");
    out.push_str("- Al configurar `database_driver = \"mysql\"` en `flowrust.toml`, el compilador activa `mysql_mode` y genera un `FromQueryResult` tolerante que decodifica columnas `DECIMAL` a `double` (`f64`), `INT`/`UNSIGNED` a `long` (`i64`) y `DATE`/`DATETIME`/`JSON` a `string`, preservando tablas heredadas sin `ALTER TABLE`.\n");
    out.push_str("- Las columnas en mayúsculas (ej. `RNC`) se normalizan a variantes `Column::Rnc` compatibles con `sea-orm-macros`, y `PageQuery` admite hasta `200` registros por página (`clamp(1, 200)`).\n\n");
    out.push_str("```toml\n# flowrust.toml\n[project]\nname = \"erp_mysql\"\nversion = \"0.1.0\"\nentry = \"src/main.fr\"\ndatabase_driver = \"mysql\"\n```\n\n");
    out.push_str("```flowrust\nuse sea_orm.Condition\nuse sea_orm.QueryOrder\n\n@table(\"myapp_producto\")\nentity Producto {\n    @primary_key\n    id: long\n    codigo: string\n    nombre: string\n    precio: Option[double]   # En MySQL DECIMAL(10,2) decodifica directo a f64\n    RNC: Option[string]      # Variante ORM generada: ProductoColumn.Rnc\n    eliminado: bool\n}\n\nstruct FiltroQuery {\n    page: Option[u64]\n    pagesize: Option[u64]\n    filter: Option[string]\n}\n\nfn prod_filter_cond(flt: Option[string]): Condition {\n    if flt.is_none() {\n        return Condition.all()\n    }\n    let f = flt.unwrap()\n    return Condition.any()\n        .add(ProductoColumn.Codigo.contains(f.clone()))\n        .add(ProductoColumn.Nombre.contains(f))\n}\n\n@group(\"/api/v1/productos\")\nmod productos_routes {\n    @get(\"/\")\n    async fn list_productos(state: AppState, q: Query[FiltroQuery]): ApiResult[Page[ProductoModel]] {\n        let flt = if q.filter.is_some() { Some(q.filter.clone().unwrap()) } else { None }\n        let sel = Producto.find()\n            .filter(ProductoColumn.Eliminado.eq(false))\n            .filter(prod_filter_cond(flt))\n            .order_by_desc(ProductoColumn.Id)\n        let pq = PageQuery { page: q.page, per_page: q.pagesize }\n        let page = paginate_select(sel, state.db, ref pq).await?\n        return ok(page)\n    }\n}\n```\n");
    out
}

fn build_llms_full_txt(llms_txt: &str, specs: &[(String, String, String)]) -> String {
    let mut out = String::with_capacity(llms_txt.len() + 32_768);
    out.push_str(llms_txt);
    out.push_str("\n================================================================================\n");
    out.push_str("DOCUMENTACIÓN COMPLETA (SPECS)\n");
    out.push_str("================================================================================\n\n");
    for (slug, title, content) in specs {
        out.push_str(&format!("--- SPEC: {slug}.md ({title}) ---\n\n"));
        out.push_str(content.trim());
        out.push_str("\n\n");
    }
    out
}

fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn cmd_fmt(path: &Path, check: bool) {
    let src = read_source(path);
    let formatted = flowrust_compiler::formatter::format_source(&src).unwrap_or_else(|err| {
        eprintln!("Error formateando '{}': {err}", path.display());
        process::exit(1);
    });

    if check {
        if src.replace("\r\n", "\n") != formatted {
            eprintln!("El archivo '{}' requiere formateo (`flowrust fmt`).", path.display());
            process::exit(1);
        }
        println!("OK: '{}' ya está formateado correctamente.", path.display());
    } else if let Err(err) = fs::write(path, formatted) {
        eprintln!("Error escribiendo '{}': {err}", path.display());
        process::exit(1);
    } else {
        println!("Formateado: '{}'.", path.display());
    }
}

fn run_migrate(path: &Path, explicit_url: Option<&str>, is_up: bool) {
    let program = flowrust_compiler::loader::load_program_from_file(path).unwrap_or_else(|err| {
        eprintln!("Error en '{}': {err}", path.display());
        process::exit(1);
    });

    let steps: Vec<flowrust_runtime::db::MigrationStep> =
        flowrust_compiler::codegen::generate_migration_steps(&program)
            .into_iter()
            .map(|(id, up_sql, down_sql)| flowrust_runtime::db::MigrationStep {
                id,
                up_sql,
                down_sql,
            })
            .collect();

    let db_url = explicit_url
        .map(str::to_string)
        .or_else(|| std::env::var("DATABASE_URL").ok())
        .unwrap_or_else(|| "sqlite://flowrust.db?mode=rwc".to_string());

    let rt = tokio::runtime::Runtime::new().unwrap_or_else(|e| {
        eprintln!("Error inicializando runtime Tokio: {e}");
        process::exit(1);
    });

    rt.block_on(async move {
        let db = sea_orm::Database::connect(&db_url).await.unwrap_or_else(|e| {
            eprintln!("No se pudo conectar a '{db_url}': {e}");
            process::exit(1);
        });

        if is_up {
            match flowrust_runtime::db::Migrator::migrate_up(&db, &steps).await {
                Ok(applied) if applied.is_empty() => {
                    println!("No hay migraciones pendientes en '{db_url}'.");
                }
                Ok(applied) => {
                    for id in applied {
                        println!("Migración aplicada: {id}");
                    }
                }
                Err(err) => {
                    eprintln!("Error aplicando migraciones: {err}");
                    process::exit(1);
                }
            }
        } else {
            match flowrust_runtime::db::Migrator::migrate_down(&db, &steps).await {
                Ok(Some(reverted)) => println!("Migración revertida: {reverted}"),
                Ok(None) => println!("No hay migraciones aplicadas para revertir."),
                Err(err) => {
                    eprintln!("Error revirtiendo migración: {err}");
                    process::exit(1);
                }
            }
        }
    });
}

fn read_manifest_options(
    project_root: &Path,
) -> (&'static str, flowrust_compiler::codegen::CodegenConfig) {
    let manifest_path = project_root.join("flowrust.toml");
    let mut db_feature = "sqlx-sqlite";
    let mut cfg = flowrust_compiler::codegen::CodegenConfig::default();

    let Ok(content) = fs::read_to_string(manifest_path) else {
        return (db_feature, cfg);
    };
    for line in content.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("database_driver") {
            let val = rest.trim_start_matches([' ', '=']).trim().trim_matches('"');
            db_feature = match val {
                "postgres" | "postgresql" => "sqlx-postgres",
                "mysql" => {
                    cfg.mysql_mode = true;
                    "sqlx-mysql"
                }
                _ => "sqlx-sqlite",
            };
        } else if let Some(rest) = trimmed.strip_prefix("jobs_backend") {
            let val = rest.trim_start_matches([' ', '=']).trim().trim_matches('"');
            cfg.enable_jobs = matches!(val, "database" | "db" | "sql");
        } else if let Some(rest) = trimmed.strip_prefix("realtime_backend") {
            let val = rest.trim_start_matches([' ', '=']).trim().trim_matches('"');
            cfg.enable_redis_realtime = val == "redis";
        }
    }
    (db_feature, cfg)
}

fn read_extra_dependencies(project_root: &Path) -> Vec<String> {
    let manifest_path = project_root.join("flowrust.toml");
    let Ok(content) = fs::read_to_string(manifest_path) else {
        return Vec::new();
    };
    let mut in_deps = false;
    let mut deps = Vec::new();
    for raw in content.lines() {
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            in_deps = trimmed == "[dependencies]";
            continue;
        }
        if in_deps {
            let name = trimmed.split('=').next().map(str::trim).unwrap_or("");
            if !matches!(
                name,
                "flowrust-runtime" | "axum" | "tokio" | "serde" | "sea-orm" | ""
            ) {
                deps.push(trimmed.to_string());
            }
        }
    }
    deps
}

fn cmd_dockerize(dir: &Path) {
    if let Err(err) = fs::create_dir_all(dir) {
        eprintln!("No se pudo crear '{}': {err}", dir.display());
        process::exit(1);
    }

    let dockerfile = r#"# Etapa 1: Compilación optimizada
FROM rust:1-slim-bookworm AS builder
WORKDIR /app
COPY .flowrust/generated ./generated
WORKDIR /app/generated
RUN cargo build --release

# Etapa 2: Imagen mínima de ejecución
FROM debian:bookworm-slim
RUN useradd -m -u 10001 flowrust
WORKDIR /app
COPY --from=builder /app/generated/target/release/*-generated /usr/local/bin/flowrust-app
USER flowrust
EXPOSE 3000
ENV SERVER_ADDR=0.0.0.0:3000
HEALTHCHECK --interval=30s --timeout=3s --start-period=5s CMD curl -f http://localhost:3000/health/live || exit 1
CMD ["flowrust-app"]
"#;

    let dockerignore = "target/\n.git/\n*.db\n.env\n";

    if let Err(err) = fs::write(dir.join("Dockerfile"), dockerfile) {
        eprintln!("Error escribiendo Dockerfile: {err}");
        process::exit(1);
    }
    if let Err(err) = fs::write(dir.join(".dockerignore"), dockerignore) {
        eprintln!("Error escribiendo .dockerignore: {err}");
        process::exit(1);
    }

    println!(
        "Archivos Docker generados en '{}': Dockerfile y .dockerignore.",
        dir.display()
    );
}

fn cmd_dev_watch(path: &Path, offline: bool, explicit_runtime: Option<&Path>) {
    let abs_path = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let watch_root = abs_path
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .to_path_buf();

    println!(
        "[flowrust dev] Vigilando cambios en '{}' (*.fr)...",
        watch_root.display()
    );

    let mut last_snapshot = snapshot_fr_mtimes(&watch_root);
    let mut child: Option<process::Child> = spawn_dev_server(path, offline, explicit_runtime);

    loop {
        std::thread::sleep(std::time::Duration::from_millis(500));
        let current = snapshot_fr_mtimes(&watch_root);
        if current != last_snapshot {
            last_snapshot = current;
            println!("\n[flowrust dev] Cambio detectado, recargando proyecto...");
            if let Some(mut proc_handle) = child.take() {
                let _ = proc_handle.kill();
                let _ = proc_handle.wait();
            }
            child = spawn_dev_server(path, offline, explicit_runtime);
        }
    }
}

fn spawn_dev_server(
    path: &Path,
    offline: bool,
    explicit_runtime: Option<&Path>,
) -> Option<process::Child> {
    let program = match flowrust_compiler::loader::load_program_from_file(path) {
        Ok(p) => p,
        Err(err) => {
            eprintln!("[flowrust dev] Error en '{}': {err}", path.display());
            return None;
        }
    };

    if let Err(diags) = flowrust_compiler::typecheck::check_program(&program) {
        for d in diags {
            eprintln!("[flowrust dev] {d}");
        }
        return None;
    }

    let gen_dir = cmd_build(path, offline, explicit_runtime);
    let mut cmd = build_cargo_run_command(&gen_dir, offline);
    match cmd.spawn() {
        Ok(c) => Some(c),
        Err(err) => {
            eprintln!("[flowrust dev] Error iniciando servidor: {err}");
            None
        }
    }
}

fn project_root_from_gen_dir(gen_dir: &Path) -> PathBuf {
    gen_dir
        .parent()
        .and_then(|p| p.parent())
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| gen_dir.to_path_buf())
}

fn build_cargo_run_command(gen_dir: &Path, offline: bool) -> Command {
    let manifest_path = gen_dir.join("Cargo.toml");
    let project_root = project_root_from_gen_dir(gen_dir);
    let mut cmd = Command::new("cargo");
    cmd.arg("run")
        .arg("--manifest-path")
        .arg(&manifest_path)
        .current_dir(&project_root);
    if offline {
        cmd.arg("--offline");
    }
    cmd
}

fn snapshot_fr_mtimes(dir: &Path) -> std::collections::BTreeMap<PathBuf, std::time::SystemTime> {
    let mut map = std::collections::BTreeMap::new();
    collect_fr_mtimes(dir, &mut map);
    map
}

fn collect_fr_mtimes(
    dir: &Path,
    out: &mut std::collections::BTreeMap<PathBuf, std::time::SystemTime>,
) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() {
            if p.file_name().and_then(|n| n.to_str()) == Some(".flowrust") {
                continue;
            }
            collect_fr_mtimes(&p, out);
        } else if p.extension().and_then(|e| e.to_str()) == Some("fr")
            && let Ok(meta) = p.metadata()
            && let Ok(mtime) = meta.modified()
        {
            out.insert(p, mtime);
        }
    }
}

fn read_source(path: &Path) -> String {
    fs::read_to_string(path).unwrap_or_else(|err| {
        eprintln!("No se pudo leer '{}': {err}", path.display());
        process::exit(1);
    })
}

fn normalize_path(p: PathBuf) -> PathBuf {
    let s = p.to_string_lossy();
    if let Some(stripped) = s.strip_prefix(r"\\?\") {
        PathBuf::from(stripped)
    } else {
        p
    }
}

fn resolve_runtime_path(explicit: Option<&Path>, start: &Path) -> Option<PathBuf> {
    if let Some(p) = explicit {
        let abs = fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
        return Some(normalize_path(abs));
    }

    let mut cur = Some(start);
    while let Some(dir) = cur {
        let candidate = dir.join("crates").join("flowrust-runtime");
        if candidate.join("Cargo.toml").exists() {
            let abs = fs::canonicalize(&candidate).unwrap_or(candidate);
            return Some(normalize_path(abs));
        }
        cur = dir.parent();
    }
    None
}

fn run_db_pull(explicit_url: Option<&str>, out_path: &Path, tables_filter: Option<&str>) {
    let db_url = explicit_url
        .map(str::to_string)
        .unwrap_or_else(|| flowrust_runtime::config::AppConfig::from_env_or_dev().database_url);
    let filter_set: Option<std::collections::HashSet<String>> = tables_filter.map(|t| {
        t.split(',')
            .map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| !s.is_empty())
            .collect()
    });

    let rt = tokio::runtime::Runtime::new().unwrap_or_else(|e| {
        eprintln!("Error iniciando runtime Tokio: {e}");
        process::exit(1);
    });

    rt.block_on(async {
        let db = sea_orm::Database::connect(&db_url)
            .await
            .unwrap_or_else(|e| {
                eprintln!("Error conectando a '{db_url}': {e}");
                process::exit(1);
            });
        match introspect_database_to_fr(&db, filter_set.as_ref()).await {
            Ok((code, count)) => {
                if let Some(parent) = out_path.parent()
                    && !parent.as_os_str().is_empty()
                {
                    let _ = fs::create_dir_all(parent);
                }
                let formatted =
                    flowrust_compiler::formatter::format_source(&code).unwrap_or(code);
                if let Err(e) = fs::write(out_path, formatted) {
                    eprintln!("Error escribiendo '{}': {e}", out_path.display());
                    process::exit(1);
                }
                println!(
                    "Introspección completada: {count} entidad(es) generadas en '{}'.",
                    out_path.display()
                );
            }
            Err(e) => {
                eprintln!("Error inspeccionando esquema: {e}");
                process::exit(1);
            }
        }
    });
}

struct IntrospectedColumn {
    name: String,
    sql_type: String,
    nullable: bool,
    is_pk: bool,
    is_unique: bool,
}

struct IntrospectedFk {
    from_col: String,
    to_table: String,
    to_col: String,
}

async fn introspect_database_to_fr(
    db: &sea_orm::DatabaseConnection,
    filter: Option<&std::collections::HashSet<String>>,
) -> Result<(String, usize), String> {
    use sea_orm::{ConnectionTrait, DbBackend, Statement};
    let backend = db.get_database_backend();

    let table_sql = match backend {
        DbBackend::Sqlite => {
            "SELECT name FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%' ORDER BY name"
        }
        DbBackend::Postgres => {
            "SELECT table_name AS name FROM information_schema.tables WHERE table_schema = 'public' AND table_type = 'BASE TABLE' ORDER BY table_name"
        }
        DbBackend::MySql => {
            "SELECT table_name AS name FROM information_schema.tables WHERE table_schema = DATABASE() AND table_type = 'BASE TABLE' ORDER BY table_name"
        }
    };

    let rows = db
        .query_all(Statement::from_string(backend, table_sql.to_string()))
        .await
        .map_err(|e| e.to_string())?;

    let mut tables = Vec::new();
    for r in rows {
        let name: String = r.try_get("", "name").map_err(|e| e.to_string())?;
        if name.starts_with("_flowrust_") || name.starts_with("django_") {
            continue;
        }
        if let Some(f) = filter
            && !f.contains(&name.to_ascii_lowercase())
        {
            continue;
        }
        tables.push(name);
    }

    let mut out = String::from("# Entidades generadas automáticamente con `flowrust db pull`\n\n");
    let mut count = 0usize;

    for table in &tables {
        let mut cols = Vec::new();
        let mut fks = Vec::new();

        match backend {
            DbBackend::Sqlite => {
                let pragma_cols = format!("PRAGMA table_info(\"{}\")", table.replace('"', "\"\""));
                let col_rows = db
                    .query_all(Statement::from_string(backend, pragma_cols))
                    .await
                    .map_err(|e| e.to_string())?;
                for cr in col_rows {
                    let name: String = cr.try_get("", "name").map_err(|e| e.to_string())?;
                    let sql_type: String = cr.try_get("", "type").unwrap_or_default();
                    let notnull: i32 = cr.try_get("", "notnull").unwrap_or(0);
                    let pk: i32 = cr.try_get("", "pk").unwrap_or(0);
                    cols.push(IntrospectedColumn {
                        name,
                        sql_type,
                        nullable: notnull == 0 && pk == 0,
                        is_pk: pk > 0,
                        is_unique: false,
                    });
                }
                let pragma_fk = format!("PRAGMA foreign_key_list(\"{}\")", table.replace('"', "\"\""));
                let fk_rows = db
                    .query_all(Statement::from_string(backend, pragma_fk))
                    .await
                    .map_err(|e| e.to_string())?;
                for fr in fk_rows {
                    let to_table: String = fr.try_get("", "table").map_err(|e| e.to_string())?;
                    let from_col: String = fr.try_get("", "from").map_err(|e| e.to_string())?;
                    let to_col: String = fr.try_get("", "to").map_err(|e| e.to_string())?;
                    fks.push(IntrospectedFk {
                        from_col,
                        to_table,
                        to_col,
                    });
                }
            }
            DbBackend::Postgres => {
                let q = format!(
                    "SELECT c.column_name, c.data_type, c.is_nullable, \
                     EXISTS(SELECT 1 FROM information_schema.table_constraints tc \
                            JOIN information_schema.key_column_usage kcu ON tc.constraint_name = kcu.constraint_name \
                            WHERE tc.table_name = c.table_name AND kcu.column_name = c.column_name AND tc.constraint_type = 'PRIMARY KEY') AS is_pk, \
                     EXISTS(SELECT 1 FROM information_schema.table_constraints tc \
                            JOIN information_schema.key_column_usage kcu ON tc.constraint_name = kcu.constraint_name \
                            WHERE tc.table_name = c.table_name AND kcu.column_name = c.column_name AND tc.constraint_type = 'UNIQUE') AS is_unique \
                     FROM information_schema.columns c \
                     WHERE c.table_schema = 'public' AND c.table_name = '{}' ORDER BY c.ordinal_position",
                    table.replace('\'', "''")
                );
                let col_rows = db
                    .query_all(Statement::from_string(backend, q))
                    .await
                    .map_err(|e| e.to_string())?;
                for cr in col_rows {
                    let name: String = cr.try_get("", "column_name").map_err(|e| e.to_string())?;
                    let sql_type: String = cr.try_get("", "data_type").unwrap_or_default();
                    let is_nullable: String = cr.try_get("", "is_nullable").unwrap_or_default();
                    let is_pk: bool = cr.try_get("", "is_pk").unwrap_or(false);
                    let is_unique: bool = cr.try_get("", "is_unique").unwrap_or(false);
                    cols.push(IntrospectedColumn {
                        name,
                        sql_type,
                        nullable: is_nullable.eq_ignore_ascii_case("YES") && !is_pk,
                        is_pk,
                        is_unique,
                    });
                }
                let fk_q = format!(
                    "SELECT kcu.column_name AS from_col, ccu.table_name AS to_table, ccu.column_name AS to_col \
                     FROM information_schema.table_constraints tc \
                     JOIN information_schema.key_column_usage kcu ON tc.constraint_name = kcu.constraint_name \
                     JOIN information_schema.constraint_column_usage ccu ON tc.constraint_name = ccu.constraint_name \
                     WHERE tc.constraint_type = 'FOREIGN KEY' AND tc.table_name = '{}'",
                    table.replace('\'', "''")
                );
                let fk_rows = db
                    .query_all(Statement::from_string(backend, fk_q))
                    .await
                    .map_err(|e| e.to_string())?;
                for fr in fk_rows {
                    fks.push(IntrospectedFk {
                        from_col: fr.try_get("", "from_col").map_err(|e| e.to_string())?,
                        to_table: fr.try_get("", "to_table").map_err(|e| e.to_string())?,
                        to_col: fr.try_get("", "to_col").map_err(|e| e.to_string())?,
                    });
                }
            }
            DbBackend::MySql => {
                let q = format!(
                    "SELECT column_name, data_type, is_nullable, column_key \
                     FROM information_schema.columns \
                     WHERE table_schema = DATABASE() AND table_name = '{}' ORDER BY ordinal_position",
                    table.replace('\'', "''")
                );
                let col_rows = db
                    .query_all(Statement::from_string(backend, q))
                    .await
                    .map_err(|e| e.to_string())?;
                for cr in col_rows {
                    let name: String = cr.try_get("", "column_name").map_err(|e| e.to_string())?;
                    let sql_type: String = cr.try_get("", "data_type").unwrap_or_default();
                    let is_nullable: String = cr.try_get("", "is_nullable").unwrap_or_default();
                    let col_key: String = cr.try_get("", "column_key").unwrap_or_default();
                    let is_pk = col_key == "PRI";
                    cols.push(IntrospectedColumn {
                        name,
                        sql_type,
                        nullable: is_nullable.eq_ignore_ascii_case("YES") && !is_pk,
                        is_pk,
                        is_unique: col_key == "UNI",
                    });
                }
                let fk_q = format!(
                    "SELECT column_name AS from_col, referenced_table_name AS to_table, referenced_column_name AS to_col \
                     FROM information_schema.key_column_usage \
                     WHERE table_schema = DATABASE() AND table_name = '{}' AND referenced_table_name IS NOT NULL",
                    table.replace('\'', "''")
                );
                let fk_rows = db
                    .query_all(Statement::from_string(backend, fk_q))
                    .await
                    .map_err(|e| e.to_string())?;
                for fr in fk_rows {
                    fks.push(IntrospectedFk {
                        from_col: fr.try_get("", "from_col").map_err(|e| e.to_string())?,
                        to_table: fr.try_get("", "to_table").map_err(|e| e.to_string())?,
                        to_col: fr.try_get("", "to_col").map_err(|e| e.to_string())?,
                    });
                }
            }
        }

        let entity_name = table_to_entity_name(table);
        out.push_str(&format!("@table(\"{table}\")\nentity {entity_name} {{\n"));
        for col in &cols {
            if col.is_pk {
                out.push_str("    @primary_key\n");
            }
            if col.is_unique {
                out.push_str("    @unique\n");
            }
            let base_ty = sql_type_to_flowrust(&col.sql_type);
            let fr_ty = if col.nullable {
                format!("Option[{base_ty}]")
            } else {
                base_ty.to_string()
            };
            out.push_str(&format!("    {}: {fr_ty}\n", col.name));
        }
        for fk in &fks {
            let target_entity = table_to_entity_name(&fk.to_table);
            let rel_field = fk
                .from_col
                .strip_suffix("_id")
                .unwrap_or(&fk.to_table)
                .to_string();
            out.push_str(&format!(
                "    @belongs_to(entity = \"{target_entity}\", from = \"{}\", to = \"{}\")\n",
                fk.from_col, fk.to_col
            ));
            out.push_str(&format!("    {rel_field}: Option[{target_entity}]\n"));
        }
        out.push_str("}\n\n");
        count += 1;
    }

    Ok((out, count))
}

fn table_to_entity_name(table: &str) -> String {
    let singular = if table.ends_with("ies") && table.len() > 3 {
        format!("{}y", &table[..table.len() - 3])
    } else if table.ends_with('s') && !table.ends_with("ss") && table.len() > 1 {
        table[..table.len() - 1].to_string()
    } else {
        table.to_string()
    };
    singular
        .split('_')
        .filter(|p| !p.is_empty())
        .map(|p| {
            let mut ch = p.chars();
            match ch.next() {
                Some(first) => first.to_ascii_uppercase().to_string() + ch.as_str(),
                None => String::new(),
            }
        })
        .collect()
}

fn sql_type_to_flowrust(sql_ty: &str) -> &'static str {
    let u = sql_ty.to_ascii_uppercase();
    if u.contains("BOOL") {
        "bool"
    } else if u.contains("INT") {
        "long"
    } else if u.contains("REAL") || u.contains("FLOAT") || u.contains("DOUBLE") || u.contains("NUMERIC") || u.contains("DECIMAL") {
        "double"
    } else if u.contains("UUID") {
        "Guid"
    } else if u.contains("TIMESTAMP") || u.contains("DATETIME") {
        "DateTime"
    } else {
        "string"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sea_orm::ConnectionTrait;

    #[test]
    fn db_pull_introspects_sqlite_tables_and_relations() {
        let rt = tokio::runtime::Runtime::new().unwrap();
        rt.block_on(async {
            let db = sea_orm::Database::connect("sqlite::memory:").await.unwrap();
            db.execute_unprepared(
                "CREATE TABLE users (id INTEGER PRIMARY KEY, email TEXT NOT NULL);
                 CREATE TABLE invoices (id INTEGER PRIMARY KEY, total REAL NOT NULL, user_id INTEGER NOT NULL, FOREIGN KEY(user_id) REFERENCES users(id));",
            )
            .await
            .unwrap();

            let (fr_code, count) = introspect_database_to_fr(&db, None).await.unwrap();
            assert_eq!(count, 2);
            assert!(fr_code.contains("@table(\"users\")"));
            assert!(fr_code.contains("entity User {"));
            assert!(fr_code.contains("@table(\"invoices\")"));
            assert!(fr_code.contains("entity Invoice {"));
            assert!(fr_code.contains("@belongs_to(entity = \"User\", from = \"user_id\", to = \"id\")"));
            assert!(flowrust_compiler::parse_source(&fr_code).is_ok());
        });
    }
}
