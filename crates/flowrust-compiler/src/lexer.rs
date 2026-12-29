use crate::{CompileError, span::Span};

#[derive(Debug, Clone, PartialEq)]
pub enum TokenKind {
    // Palabras clave
    Fn,
    Async,
    Struct,
    Entity,
    Interface,
    Impl,
    Mod,
    Import,
    Use,
    Enum,
    Match,
    Test,
    Validator,
    Type,
    Let,
    Mut,
    Ref,
    Return,
    If,
    Else,
    For,
    In,
    While,
    And,
    Or,
    Not,
    True,
    False,
    Await,

    // Literales e identificadores
    Ident(String),
    Int(i64),
    Float(f64),
    Str(String),
    FStr(String),

    // Delimitadores y puntuación
    At,        // @
    LBrace,    // {
    RBrace,    // }
    LParen,    // (
    RParen,    // )
    LBracket,  // [
    RBracket,  // ]
    Comma,     // ,
    Colon,     // :
    ColonColon,// ::
    Dot,       // .
    DotDot,    // ..
    Arrow,     // ->
    Semicolon, // ;
    Question,  // ?
    QuestionQuestion, // ??
    Pipe,      // |

    // Operadores
    Eq,        // =
    EqEq,      // ==
    FatArrow,  // =>
    NotEq,     // !=
    Lt,        // <
    LtEq,      // <=
    Gt,        // >
    GtEq,      // >=
    Plus,      // +
    Minus,     // -
    Star,      // *
    Slash,     // /
    Percent,   // %

    // Control de línea y fin de archivo
    Newline,
    Eof,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Token {
    pub kind: TokenKind,
    pub span: Span,
}

pub fn tokenize(source: &str) -> Result<Vec<Token>, CompileError> {
    Lexer::new(source).tokenize_all()
}

struct Lexer<'a> {
    src: &'a str,
    bytes: &'a [u8],
    pos: usize,
    line: usize,
    col: usize,
    paren_depth: usize,
    bracket_depth: usize,
}

impl<'a> Lexer<'a> {
    fn new(src: &'a str) -> Self {
        Self {
            src,
            bytes: src.as_bytes(),
            pos: 0,
            line: 1,
            col: 1,
            paren_depth: 0,
            bracket_depth: 0,
        }
    }

    fn peek(&self) -> Option<char> {
        self.src[self.pos..].chars().next()
    }

    fn peek_next(&self) -> Option<char> {
        let mut iter = self.src[self.pos..].chars();
        iter.next()?;
        iter.next()
    }

    fn advance(&mut self) -> Option<char> {
        let ch = self.peek()?;
        self.pos += ch.len_utf8();
        if ch == '\n' {
            self.line += 1;
            self.col = 1;
        } else {
            self.col += 1;
        }
        Some(ch)
    }

    fn skip_line_comment(&mut self) {
        while let Some(ch) = self.peek() {
            if ch == '\n' {
                break;
            }
            self.advance();
        }
    }

    fn tokenize_all(&mut self) -> Result<Vec<Token>, CompileError> {
        let mut tokens = Vec::new();

        while let Some(ch) = self.peek() {
            match ch {
                ' ' | '\t' | '\r' => {
                    self.advance();
                }
                '\n' => {
                    let start = self.pos;
                    let line = self.line;
                    let col = self.col;
                    self.advance();
                    if self.paren_depth == 0
                        && self.bracket_depth == 0
                        && !matches!(tokens.last().map(|t: &Token| &t.kind), Some(TokenKind::Newline))
                    {
                        tokens.push(Token {
                            kind: TokenKind::Newline,
                            span: Span::new(start, self.pos, line, col),
                        });
                    }
                }
                '#' => {
                    self.skip_line_comment();
                }
                '/' if self.peek_next() == Some('/') => {
                    self.skip_line_comment();
                }
                'f' if self.peek_next() == Some('"') => {
                    let tok = self.lex_string(true)?;
                    tokens.push(tok);
                }
                '"' => {
                    let tok = self.lex_string(false)?;
                    tokens.push(tok);
                }
                c if c.is_ascii_digit() => {
                    tokens.push(self.lex_number()?);
                }
                c if is_ident_start(c) => {
                    tokens.push(self.lex_ident_or_keyword());
                }
                _ => {
                    tokens.push(self.lex_symbol()?);
                }
            }
        }

        tokens.push(Token {
            kind: TokenKind::Eof,
            span: Span::new(self.pos, self.pos, self.line, self.col),
        });

        Ok(tokens)
    }

    fn lex_string(&mut self, is_fstring: bool) -> Result<Token, CompileError> {
        let start = self.pos;
        let line = self.line;
        let col = self.col;

        if is_fstring {
            self.advance(); // 'f'
        }
        self.advance(); // '"'

        let mut value = String::new();
        let mut terminated = false;

        while let Some(ch) = self.advance() {
            match ch {
                '"' => {
                    terminated = true;
                    break;
                }
                '\\' => {
                    let escaped = self.advance().ok_or_else(|| CompileError::LexError {
                        message: "Secuencia de escape incompleta en cadena".to_string(),
                        line: self.line,
                        col: self.col,
                    })?;
                    match escaped {
                        'n' => value.push('\n'),
                        't' => value.push('\t'),
                        'r' => value.push('\r'),
                        '\\' => value.push('\\'),
                        '"' => value.push('"'),
                        other => {
                            value.push('\\');
                            value.push(other);
                        }
                    }
                }
                other => value.push(other),
            }
        }

        if !terminated {
            return Err(CompileError::LexError {
                message: "Cadena sin cerrar".to_string(),
                line,
                col,
            });
        }

        let kind = if is_fstring {
            TokenKind::FStr(value)
        } else {
            TokenKind::Str(value)
        };

        Ok(Token {
            kind,
            span: Span::new(start, self.pos, line, col),
        })
    }

    fn lex_number(&mut self) -> Result<Token, CompileError> {
        let start = self.pos;
        let line = self.line;
        let col = self.col;
        let mut is_float = false;

        while let Some(ch) = self.peek() {
            if ch.is_ascii_digit() || ch == '_' {
                self.advance();
            } else if ch == '.' && !is_float && self.peek_next().is_some_and(|n| n.is_ascii_digit())
            {
                is_float = true;
                self.advance();
            } else {
                break;
            }
        }

        let raw: String = self.src[start..self.pos].chars().filter(|&c| c != '_').collect();
        let kind = if is_float {
            let val = raw.parse::<f64>().map_err(|_| CompileError::LexError {
                message: format!("Literal flotante inválido: {raw}"),
                line,
                col,
            })?;
            TokenKind::Float(val)
        } else {
            let val = raw.parse::<i64>().map_err(|_| CompileError::LexError {
                message: format!("Literal entero inválido: {raw}"),
                line,
                col,
            })?;
            TokenKind::Int(val)
        };

        Ok(Token {
            kind,
            span: Span::new(start, self.pos, line, col),
        })
    }

    fn lex_ident_or_keyword(&mut self) -> Token {
        let start = self.pos;
        let line = self.line;
        let col = self.col;

        while let Some(ch) = self.peek() {
            if is_ident_continue(ch) {
                self.advance();
            } else {
                break;
            }
        }

        let text = &self.src[start..self.pos];
        let kind = match text {
            "fn" => TokenKind::Fn,
            "async" => TokenKind::Async,
            "struct" => TokenKind::Struct,
            "entity" => TokenKind::Entity,
            "interface" => TokenKind::Interface,
            "impl" => TokenKind::Impl,
            "mod" => TokenKind::Mod,
            "import" => TokenKind::Import,
            "use" => TokenKind::Use,
            "enum" => TokenKind::Enum,
            "match" => TokenKind::Match,
            "test" => TokenKind::Test,
            "validator" => TokenKind::Validator,
            "type" => TokenKind::Type,
            "let" => TokenKind::Let,
            "mut" => TokenKind::Mut,
            "ref" => TokenKind::Ref,
            "return" => TokenKind::Return,
            "if" => TokenKind::If,
            "else" => TokenKind::Else,
            "for" => TokenKind::For,
            "in" => TokenKind::In,
            "while" => TokenKind::While,
            "and" => TokenKind::And,
            "or" => TokenKind::Or,
            "not" => TokenKind::Not,
            "true" => TokenKind::True,
            "false" => TokenKind::False,
            "await" => TokenKind::Await,
            _ => TokenKind::Ident(text.to_string()),
        };

        Token {
            kind,
            span: Span::new(start, self.pos, line, col),
        }
    }

    fn lex_symbol(&mut self) -> Result<Token, CompileError> {
        let start = self.pos;
        let line = self.line;
        let col = self.col;
        let ch = self.advance().unwrap();

        let kind = match ch {
            '@' => TokenKind::At,
            '{' => TokenKind::LBrace,
            '}' => TokenKind::RBrace,
            '(' => {
                self.paren_depth += 1;
                TokenKind::LParen
            }
            ')' => {
                self.paren_depth = self.paren_depth.saturating_sub(1);
                TokenKind::RParen
            }
            '[' => {
                self.bracket_depth += 1;
                TokenKind::LBracket
            }
            ']' => {
                self.bracket_depth = self.bracket_depth.saturating_sub(1);
                TokenKind::RBracket
            }
            ',' => TokenKind::Comma,
            ';' => TokenKind::Semicolon,
            '?' => {
                if self.peek() == Some('?') {
                    self.advance();
                    TokenKind::QuestionQuestion
                } else {
                    TokenKind::Question
                }
            }
            '|' => TokenKind::Pipe,
            '+' => TokenKind::Plus,
            '*' => TokenKind::Star,
            '/' => TokenKind::Slash,
            '%' => TokenKind::Percent,
            ':' => {
                if self.peek() == Some(':') {
                    self.advance();
                    TokenKind::ColonColon
                } else {
                    TokenKind::Colon
                }
            }
            '.' => {
                if self.peek() == Some('.') {
                    self.advance();
                    TokenKind::DotDot
                } else {
                    TokenKind::Dot
                }
            }
            '-' => {
                if self.peek() == Some('>') {
                    self.advance();
                    TokenKind::Arrow
                } else {
                    TokenKind::Minus
                }
            }
            '=' => {
                if self.peek() == Some('=') {
                    self.advance();
                    TokenKind::EqEq
                } else if self.peek() == Some('>') {
                    self.advance();
                    TokenKind::FatArrow
                } else {
                    TokenKind::Eq
                }
            }
            '!' => {
                if self.peek() == Some('=') {
                    self.advance();
                    TokenKind::NotEq
                } else {
                    return Err(CompileError::LexError {
                        message: "Carácter inesperado '!'; usa 'not' para negación lógica"
                            .to_string(),
                        line,
                        col,
                    });
                }
            }
            '<' => {
                if self.peek() == Some('=') {
                    self.advance();
                    TokenKind::LtEq
                } else {
                    TokenKind::Lt
                }
            }
            '>' => {
                if self.peek() == Some('=') {
                    self.advance();
                    TokenKind::GtEq
                } else {
                    TokenKind::Gt
                }
            }
            other => {
                let _ = self.bytes;
                return Err(CompileError::LexError {
                    message: format!("Carácter inesperado '{other}'"),
                    line,
                    col,
                });
            }
        };

        Ok(Token {
            kind,
            span: Span::new(start, self.pos, line, col),
        })
    }
}

fn is_ident_start(c: char) -> bool {
    c.is_ascii_alphabetic() || c == '_'
}

fn is_ident_continue(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lexes_readable_keywords_fstrings_and_attributes() {
        let src = r#"
# Comentario
@table("tasks")
fn greet(ref name: str) -> str {
    if not name.is_empty() and true {
        return f"Hola {name}"
    }
}
"#;
        let tokens = tokenize(src).unwrap();
        assert!(tokens.iter().any(|t| t.kind == TokenKind::At));
        assert!(tokens.iter().any(|t| t.kind == TokenKind::Not));
        assert!(tokens.iter().any(|t| t.kind == TokenKind::And));
        assert!(tokens.iter().any(|t| matches!(&t.kind, TokenKind::FStr(s) if s == "Hola {name}")));
    }

    #[test]
    fn suppresses_newlines_inside_parens() {
        let src = "foo(\n  1,\n  2\n)\n";
        let tokens = tokenize(src).unwrap();
        let newline_count = tokens.iter().filter(|t| t.kind == TokenKind::Newline).count();
        assert_eq!(newline_count, 1);
    }

    #[test]
    fn reports_unterminated_string_with_line_and_col() {
        let err = tokenize("let x = \"abc").unwrap_err();
        match err {
            CompileError::LexError { line, col, .. } => {
                assert_eq!(line, 1);
                assert_eq!(col, 9);
            }
            _ => panic!("Se esperaba LexError"),
        }
    }
}
