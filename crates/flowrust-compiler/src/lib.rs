//! Compilador/transpilador de FlowRust (`.fr` -> proyecto Rust).

pub mod ast;
pub mod codegen;
pub mod formatter;
pub mod lexer;
pub mod loader;
pub mod openapi;
pub mod parser;
pub mod source_map;
pub mod span;
pub mod typecheck;

#[derive(Debug, thiserror::Error)]
pub enum CompileError {
    #[error("[línea {line}, col {col}] Error léxico: {message}")]
    LexError {
        message: String,
        line: usize,
        col: usize,
    },

    #[error("[línea {line}, col {col}] Error sintáctico: {message}")]
    ParseError {
        message: String,
        line: usize,
        col: usize,
    },

    #[error("Error de generación de código: {message}")]
    CodegenError { message: String },

    #[error("Error de lectura en '{path}': {message}")]
    IoError { path: String, message: String },
}

/// Tokeniza y parsea código fuente FlowRust (`.fr`) en un `ast::Program`.
pub fn parse_source(source: &str) -> Result<ast::Program, CompileError> {
    let tokens = lexer::tokenize(source)?;
    parser::parse(tokens)
}

/// Compila código fuente FlowRust (`.fr`) directamente a código Rust.
pub fn compile_to_rust(source: &str) -> Result<String, CompileError> {
    let program = parse_source(source)?;
    codegen::generate_rust(&program)
}

pub fn compiler_status() -> &'static str {
    "flowrust-compiler v0.1.0 (Fase 8: Multi-archivo, Enum/Match, OpenAPI 3.1 y Fmt activos)"
}
