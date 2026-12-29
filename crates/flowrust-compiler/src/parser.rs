use crate::{
    CompileError,
    ast::*,
    lexer::{Token, TokenKind},
    span::{Span, Spanned},
};

pub fn parse(tokens: Vec<Token>) -> Result<Program, CompileError> {
    Parser::new(tokens).parse_program()
}

struct Parser {
    tokens: Vec<Token>,
    pos: usize,
}

impl Parser {
    fn new(tokens: Vec<Token>) -> Self {
        Self { tokens, pos: 0 }
    }

    fn peek(&self) -> &Token {
        self.tokens.get(self.pos).unwrap_or_else(|| self.tokens.last().unwrap())
    }

    fn peek_kind(&self) -> &TokenKind {
        &self.peek().kind
    }

    fn peek_next_kind(&self) -> Option<&TokenKind> {
        self.tokens.get(self.pos + 1).map(|t| &t.kind)
    }

    fn advance(&mut self) -> Token {
        let tok = self.peek().clone();
        if self.pos + 1 < self.tokens.len() {
            self.pos += 1;
        }
        tok
    }

    fn skip_newlines(&mut self) {
        while matches!(self.peek_kind(), TokenKind::Newline | TokenKind::Semicolon) {
            self.advance();
        }
    }

    fn eat_stmt_end(&mut self) -> Result<(), CompileError> {
        match self.peek_kind() {
            TokenKind::Newline | TokenKind::Semicolon => {
                self.skip_newlines();
                Ok(())
            }
            TokenKind::RBrace | TokenKind::Eof => Ok(()),
            _ => Err(self.error_here("Se esperaba fin de línea, ';' o '}'")),
        }
    }

    fn expect(&mut self, expected: TokenKind, msg: &str) -> Result<Token, CompileError> {
        if *self.peek_kind() == expected {
            Ok(self.advance())
        } else {
            Err(self.error_here(msg))
        }
    }

    fn expect_ident(&mut self, msg: &str) -> Result<(String, Span), CompileError> {
        let tok = self.peek().clone();
        match tok.kind {
            TokenKind::Ident(name) => {
                self.advance();
                Ok((name, tok.span))
            }
            _ => Err(self.error_here(msg)),
        }
    }

    fn peek_attr_key(&self) -> Option<String> {
        match self.peek_kind() {
            TokenKind::Ident(s) => Some(s.clone()),
            TokenKind::Entity => Some("entity".to_string()),
            TokenKind::Type => Some("type".to_string()),
            TokenKind::In => Some("in".to_string()),
            TokenKind::For => Some("for".to_string()),
            TokenKind::Mod => Some("mod".to_string()),
            _ => None,
        }
    }

    fn error_here(&self, message: impl Into<String>) -> CompileError {
        let tok = self.peek();
        CompileError::ParseError {
            message: message.into(),
            line: tok.span.line,
            col: tok.span.col,
        }
    }

    fn parse_program(&mut self) -> Result<Program, CompileError> {
        let mut items = Vec::new();
        self.skip_newlines();
        while !matches!(self.peek_kind(), TokenKind::Eof) {
            items.push(self.parse_item()?);
            self.skip_newlines();
        }
        Ok(Program { items })
    }

    fn parse_attributes(&mut self) -> Result<Vec<Spanned<Attribute>>, CompileError> {
        let mut attrs = Vec::new();
        while matches!(self.peek_kind(), TokenKind::At) {
            let at = self.advance();
            let (name, end_span) = self.expect_ident("Se esperaba nombre de atributo tras '@'")?;
            let mut span = at.span.merge(end_span);
            let mut args = Vec::new();

            if matches!(self.peek_kind(), TokenKind::LParen) {
                self.advance();
                while !matches!(self.peek_kind(), TokenKind::RParen | TokenKind::Eof) {
                    if let Some(key) = self.peek_attr_key()
                        && matches!(self.peek_next_kind(), Some(TokenKind::Eq))
                    {
                        self.advance(); // key
                        self.advance(); // '='
                        let value = self.parse_expr(true)?;
                        args.push(AttrArg::Named { key, value });
                    } else {
                        let expr = self.parse_expr(true)?;
                        args.push(AttrArg::Positional(expr));
                    }

                    if matches!(self.peek_kind(), TokenKind::Comma) {
                        self.advance();
                    } else {
                        break;
                    }
                }
                let close = self.expect(TokenKind::RParen, "Se esperaba ')' cerrando atributo")?;
                span = span.merge(close.span);
            }

            attrs.push(Spanned::new(Attribute { name, args }, span));
            self.skip_newlines();
        }
        Ok(attrs)
    }

    fn parse_item(&mut self) -> Result<Spanned<Item>, CompileError> {
        let attrs = self.parse_attributes()?;
        let start_span = attrs
            .first()
            .map(|a| a.span)
            .unwrap_or_else(|| self.peek().span);

        match self.peek_kind() {
            TokenKind::Import => {
                if !attrs.is_empty() {
                    return Err(self.error_here("'import' no acepta atributos"));
                }
                self.advance();
                let tok = self.peek().clone();
                let path = match tok.kind {
                    TokenKind::Str(s) => {
                        self.advance();
                        s
                    }
                    _ => return Err(self.error_here("Se esperaba ruta entre comillas tras 'import'")),
                };
                self.eat_stmt_end()?;
                Ok(Spanned::new(Item::Import(path), start_span.merge(tok.span)))
            }
            TokenKind::Use => {
                if !attrs.is_empty() {
                    return Err(self.error_here("'use' no acepta atributos"));
                }
                self.advance();
                let mut use_path = String::new();
                let mut last_span = start_span;
                while !matches!(
                    self.peek_kind(),
                    TokenKind::Newline | TokenKind::Semicolon | TokenKind::Eof
                ) {
                    let tok = self.peek().clone();
                    last_span = tok.span;
                    self.advance();
                    match &tok.kind {
                        TokenKind::Ident(s) => {
                            if s == "as" {
                                use_path.push_str(" as ");
                            } else {
                                use_path.push_str(s);
                            }
                        }
                        TokenKind::Dot | TokenKind::ColonColon => use_path.push_str("::"),
                        TokenKind::Star => use_path.push('*'),
                        TokenKind::Comma => use_path.push_str(", "),
                        TokenKind::LBrace => use_path.push('{'),
                        TokenKind::RBrace => use_path.push('}'),
                        _ => {
                            return Err(self.error_here("Token inesperado en declaración 'use'"));
                        }
                    }
                }
                if use_path.is_empty() {
                    return Err(self.error_here("Se esperaba una ruta de módulo tras 'use'"));
                }
                self.eat_stmt_end()?;
                Ok(Spanned::new(Item::Use(use_path), start_span.merge(last_span)))
            }
            TokenKind::Enum => {
                let decl = self.parse_enum(attrs)?;
                let span = start_span.merge(self.tokens[self.pos.saturating_sub(1)].span);
                Ok(Spanned::new(Item::Enum(decl), span))
            }
            TokenKind::Entity => {
                let decl = self.parse_entity(attrs)?;
                let span = start_span.merge(self.tokens[self.pos.saturating_sub(1)].span);
                Ok(Spanned::new(Item::Entity(decl), span))
            }
            TokenKind::Struct => {
                let decl = self.parse_struct(attrs)?;
                let span = start_span.merge(self.tokens[self.pos.saturating_sub(1)].span);
                Ok(Spanned::new(Item::Struct(decl), span))
            }
            TokenKind::Type => {
                if !attrs.is_empty() {
                    return Err(self.error_here("Los alias 'type' no aceptan atributos aquí"));
                }
                self.advance();
                let (name, _) = self.expect_ident("Se esperaba nombre de alias de tipo")?;
                let generics = self.parse_generic_params()?;
                self.expect(TokenKind::Eq, "Se esperaba '=' en alias de tipo")?;
                let ty = self.parse_type()?;
                let end_span = ty.span;
                self.eat_stmt_end()?;
                Ok(Spanned::new(
                    Item::TypeAlias { name, generics, ty },
                    start_span.merge(end_span),
                ))
            }
            TokenKind::Interface => {
                let decl = self.parse_interface(attrs)?;
                let span = start_span.merge(self.tokens[self.pos.saturating_sub(1)].span);
                Ok(Spanned::new(Item::Interface(decl), span))
            }
            TokenKind::Impl => {
                if !attrs.is_empty() {
                    return Err(self.error_here("Los bloques 'impl' no aceptan atributos aquí"));
                }
                let decl = self.parse_impl()?;
                let span = start_span.merge(self.tokens[self.pos.saturating_sub(1)].span);
                Ok(Spanned::new(Item::Impl(decl), span))
            }
            TokenKind::Mod => {
                let decl = self.parse_mod(attrs)?;
                let span = start_span.merge(self.tokens[self.pos.saturating_sub(1)].span);
                Ok(Spanned::new(Item::Mod(decl), span))
            }
            TokenKind::Async | TokenKind::Fn => {
                let decl = self.parse_fn(attrs)?;
                let span = start_span.merge(self.tokens[self.pos.saturating_sub(1)].span);
                Ok(Spanned::new(Item::Function(decl), span))
            }
            TokenKind::Test => {
                if !attrs.is_empty() {
                    return Err(self.error_here("Los bloques 'test' no aceptan atributos"));
                }
                self.advance();
                let tok = self.peek().clone();
                let name = match tok.kind {
                    TokenKind::Str(s) => {
                        self.advance();
                        s
                    }
                    _ => return Err(self.error_here("Se esperaba nombre entre comillas tras 'test'")),
                };
                let body = self.parse_block()?;
                let span = start_span.merge(self.tokens[self.pos.saturating_sub(1)].span);
                Ok(Spanned::new(Item::Test(TestDecl { name, body }), span))
            }
            TokenKind::Validator => {
                if !attrs.is_empty() {
                    return Err(self.error_here("Los bloques 'validator' no aceptan atributos"));
                }
                let decl = self.parse_validator()?;
                let span = start_span.merge(self.tokens[self.pos.saturating_sub(1)].span);
                Ok(Spanned::new(Item::Validator(decl), span))
            }
            _ => Err(self.error_here(
                "Se esperaba una declaración ('entity', 'struct', 'interface', 'impl', 'mod', 'validator', 'fn' o 'async fn')",
            )),
        }
    }

    fn parse_enum(&mut self, attrs: Vec<Spanned<Attribute>>) -> Result<EnumDecl, CompileError> {
        self.advance(); // enum
        let (name, _) = self.expect_ident("Se esperaba nombre de enum")?;
        self.expect(TokenKind::LBrace, "Se esperaba '{' en enum")?;
        self.skip_newlines();

        let mut variants = Vec::new();
        while !matches!(self.peek_kind(), TokenKind::RBrace | TokenKind::Eof) {
            let (vname, _) = self.expect_ident("Se esperaba nombre de variante")?;
            if matches!(self.peek_kind(), TokenKind::LParen) {
                self.advance();
                let mut types = Vec::new();
                while !matches!(self.peek_kind(), TokenKind::RParen | TokenKind::Eof) {
                    types.push(self.parse_type()?);
                    if matches!(self.peek_kind(), TokenKind::Comma) {
                        self.advance();
                    } else {
                        break;
                    }
                }
                self.expect(TokenKind::RParen, "Se esperaba ')' en variante de enum")?;
                variants.push(EnumVariant::Tuple { name: vname, types });
            } else if matches!(self.peek_kind(), TokenKind::LBrace) {
                let fields = self.parse_field_list()?;
                variants.push(EnumVariant::Struct { name: vname, fields });
            } else {
                variants.push(EnumVariant::Unit(vname));
            }
            if matches!(self.peek_kind(), TokenKind::Comma) {
                self.advance();
            }
            self.skip_newlines();
        }

        self.expect(TokenKind::RBrace, "Se esperaba '}' cerrando enum")?;
        Ok(EnumDecl {
            attrs,
            name,
            variants,
        })
    }

    fn parse_entity(&mut self, attrs: Vec<Spanned<Attribute>>) -> Result<EntityDecl, CompileError> {
        self.advance(); // entity
        let (name, _) = self.expect_ident("Se esperaba nombre de entidad")?;
        let fields = self.parse_field_list()?;
        Ok(EntityDecl {
            attrs,
            name,
            fields,
        })
    }

    fn parse_generic_params(&mut self) -> Result<Vec<String>, CompileError> {
        if !matches!(self.peek_kind(), TokenKind::LBracket) {
            return Ok(Vec::new());
        }
        self.advance(); // [
        let mut generics = Vec::new();
        while !matches!(self.peek_kind(), TokenKind::RBracket | TokenKind::Eof) {
            let (param, _) = self.expect_ident("Se esperaba nombre de parámetro genérico")?;
            generics.push(param);
            if matches!(self.peek_kind(), TokenKind::Comma) {
                self.advance();
            } else {
                break;
            }
        }
        self.expect(TokenKind::RBracket, "Se esperaba ']' cerrando genéricos")?;
        Ok(generics)
    }

    fn parse_struct(&mut self, attrs: Vec<Spanned<Attribute>>) -> Result<StructDecl, CompileError> {
        self.advance(); // struct
        let (name, _) = self.expect_ident("Se esperaba nombre de struct")?;
        let generics = self.parse_generic_params()?;
        let fields = self.parse_field_list()?;
        Ok(StructDecl {
            attrs,
            name,
            generics,
            fields,
        })
    }

    fn parse_field_list(&mut self) -> Result<Vec<Spanned<FieldDecl>>, CompileError> {
        self.expect(TokenKind::LBrace, "Se esperaba '{' para iniciar campos")?;
        self.skip_newlines();
        let mut fields = Vec::new();

        while !matches!(self.peek_kind(), TokenKind::RBrace | TokenKind::Eof) {
            let attrs = self.parse_attributes()?;
            let (name, name_span) = self.expect_ident("Se esperaba nombre de campo")?;
            self.expect(TokenKind::Colon, "Se esperaba ':' después del nombre de campo")?;
            let ty = self.parse_type()?;
            let span = attrs
                .first()
                .map(|a| a.span)
                .unwrap_or(name_span)
                .merge(ty.span);
            fields.push(Spanned::new(FieldDecl { attrs, name, ty }, span));

            if matches!(self.peek_kind(), TokenKind::Comma) {
                self.advance();
            }
            self.skip_newlines();
        }

        self.expect(TokenKind::RBrace, "Se esperaba '}' al finalizar campos")?;
        Ok(fields)
    }

    fn parse_interface(
        &mut self,
        attrs: Vec<Spanned<Attribute>>,
    ) -> Result<InterfaceDecl, CompileError> {
        self.advance(); // interface
        let (name, _) = self.expect_ident("Se esperaba nombre de interface")?;
        self.expect(TokenKind::LBrace, "Se esperaba '{' en interface")?;
        self.skip_newlines();

        let mut methods = Vec::new();
        while !matches!(self.peek_kind(), TokenKind::RBrace | TokenKind::Eof) {
            let m_attrs = self.parse_attributes()?;
            let sig = self.parse_fn_sig(m_attrs)?;
            let span = self.tokens[self.pos.saturating_sub(1)].span;
            methods.push(Spanned::new(sig, span));
            self.skip_newlines();
        }

        self.expect(TokenKind::RBrace, "Se esperaba '}' cerrando interface")?;
        Ok(InterfaceDecl {
            attrs,
            name,
            methods,
        })
    }

    fn parse_validator(&mut self) -> Result<ValidatorDecl, CompileError> {
        self.advance(); // validator
        let (name, _) = self.expect_ident("Se esperaba el nombre del validator")?;
        self.expect(TokenKind::For, "Se esperaba 'for' tras el nombre del validator")?;
        let (target, _) = self.expect_ident("Se esperaba el nombre del struct objetivo tras 'for'")?;
        let rules = self.parse_validator_rules()?;
        Ok(ValidatorDecl { name, target, rules })
    }

    fn parse_validator_rules(&mut self) -> Result<Vec<Spanned<ValidatorRule>>, CompileError> {
        self.expect(TokenKind::LBrace, "Se esperaba '{' en bloque validator")?;
        self.skip_newlines();
        let mut rules = Vec::new();
        while !matches!(self.peek_kind(), TokenKind::RBrace | TokenKind::Eof) {
            let r_start = self.peek().span;
            let rule = match self.peek_kind() {
                TokenKind::Ident(id) if id == "when" || id == "unless" => {
                    let is_when = id == "when";
                    self.advance();
                    self.expect(TokenKind::LParen, "Se esperaba '(' tras 'when'/'unless'")?;
                    let condition = self.parse_expr(true)?;
                    self.expect(TokenKind::RParen, "Se esperaba ')' tras la condición")?;
                    let nested = self.parse_validator_rules()?;
                    if is_when {
                        ValidatorRule::When { condition, rules: nested }
                    } else {
                        ValidatorRule::Unless { condition, rules: nested }
                    }
                }
                _ => {
                    let chain = self.parse_expr(true)?;
                    let field = extract_rule_for_field(&chain.node).ok_or_else(|| {
                        CompileError::ParseError {
                            message: "Cada regla en 'validator' debe iniciar con 'rule_for(campo)...' o 'when(...)' / 'unless(...)'".to_string(),
                            line: chain.span.line,
                            col: chain.span.col,
                        }
                    })?;
                    ValidatorRule::RuleFor { field, chain }
                }
            };
            let r_span = r_start.merge(self.tokens[self.pos.saturating_sub(1)].span);
            rules.push(Spanned::new(rule, r_span));
            self.skip_newlines();
        }
        self.expect(TokenKind::RBrace, "Se esperaba '}' cerrando el bloque validator")?;
        Ok(rules)
    }

    fn parse_impl(&mut self) -> Result<ImplDecl, CompileError> {
        self.advance(); // impl
        let first_ty = self.parse_type()?;
        let (trait_ref, target) = if matches!(self.peek_kind(), TokenKind::For) {
            self.advance();
            let target_ty = self.parse_type()?;
            (Some(first_ty), target_ty)
        } else {
            (None, first_ty)
        };

        self.expect(TokenKind::LBrace, "Se esperaba '{' en bloque impl")?;
        self.skip_newlines();

        let mut items = Vec::new();
        while !matches!(self.peek_kind(), TokenKind::RBrace | TokenKind::Eof) {
            if matches!(self.peek_kind(), TokenKind::Type) {
                let start = self.advance().span;
                let (name, _) = self.expect_ident("Se esperaba nombre de tipo asociado")?;
                self.expect(TokenKind::Eq, "Se esperaba '=' en type alias")?;
                let ty = self.parse_type()?;
                let span = start.merge(ty.span);
                self.eat_stmt_end()?;
                items.push(Spanned::new(ImplItem::TypeAlias { name, ty }, span));
            } else {
                let attrs = self.parse_attributes()?;
                let func = self.parse_fn(attrs)?;
                let span = self.tokens[self.pos.saturating_sub(1)].span;
                items.push(Spanned::new(ImplItem::Function(func), span));
            }
            self.skip_newlines();
        }

        self.expect(TokenKind::RBrace, "Se esperaba '}' cerrando bloque impl")?;
        Ok(ImplDecl {
            trait_ref,
            target,
            items,
        })
    }

    fn parse_mod(&mut self, attrs: Vec<Spanned<Attribute>>) -> Result<ModDecl, CompileError> {
        self.advance(); // mod
        let (name, _) = self.expect_ident("Se esperaba nombre de módulo")?;
        self.expect(TokenKind::LBrace, "Se esperaba '{' en módulo")?;
        self.skip_newlines();

        let mut items = Vec::new();
        while !matches!(self.peek_kind(), TokenKind::RBrace | TokenKind::Eof) {
            items.push(self.parse_item()?);
            self.skip_newlines();
        }

        self.expect(TokenKind::RBrace, "Se esperaba '}' cerrando módulo")?;
        Ok(ModDecl { attrs, name, items })
    }

    fn parse_fn_sig(&mut self, attrs: Vec<Spanned<Attribute>>) -> Result<FnSig, CompileError> {
        let is_async = if matches!(self.peek_kind(), TokenKind::Async) {
            self.advance();
            true
        } else {
            false
        };

        self.expect(TokenKind::Fn, "Se esperaba 'fn'")?;
        let (name, _) = self.expect_ident("Se esperaba nombre de función")?;
        let generics = self.parse_generic_params()?;
        self.expect(TokenKind::LParen, "Se esperaba '(' en parámetros de función")?;

        let mut params = Vec::new();
        while !matches!(self.peek_kind(), TokenKind::RParen | TokenKind::Eof) {
            params.push(self.parse_param()?);
            if matches!(self.peek_kind(), TokenKind::Comma) {
                self.advance();
            } else {
                break;
            }
        }
        self.expect(TokenKind::RParen, "Se esperaba ')' cerrando parámetros")?;

        let return_type = if matches!(self.peek_kind(), TokenKind::Arrow | TokenKind::Colon) {
            self.advance();
            Some(self.parse_type()?)
        } else {
            None
        };

        Ok(FnSig {
            attrs,
            is_async,
            name,
            generics,
            params,
            return_type,
        })
    }

    fn parse_fn(&mut self, attrs: Vec<Spanned<Attribute>>) -> Result<FnDecl, CompileError> {
        let sig = self.parse_fn_sig(attrs)?;
        let body = self.parse_block()?;
        Ok(FnDecl { sig, body })
    }

    fn parse_param(&mut self) -> Result<Spanned<Param>, CompileError> {
        let start = self.peek().span;

        if self.is_self_param_ahead() {
            let by_ref = if matches!(self.peek_kind(), TokenKind::Ref | TokenKind::In) {
                self.advance();
                true
            } else {
                false
            };
            let mutable = if matches!(self.peek_kind(), TokenKind::Mut) {
                self.advance();
                true
            } else {
                false
            };
            let (_, end) = self.expect_ident("Se esperaba 'self'")?;
            return Ok(Spanned::new(
                Param::SelfParam { by_ref, mutable },
                start.merge(end),
            ));
        }

        let pattern = self.parse_param_pattern()?;
        self.expect(TokenKind::Colon, "Se esperaba ':' y tipo explícito en parámetro")?;
        let ty = self.parse_type()?;
        let span = start.merge(ty.span);
        Ok(Spanned::new(Param::Typed { pattern, ty }, span))
    }

    fn is_self_param_ahead(&self) -> bool {
        match self.peek_kind() {
            TokenKind::Ident(s) if s == "self" => true,
            TokenKind::Ref | TokenKind::In | TokenKind::Mut => {
                matches!(self.peek_next_kind(), Some(TokenKind::Ident(s)) if s == "self")
            }
            _ => false,
        }
    }

    fn parse_param_pattern(&mut self) -> Result<ParamPattern, CompileError> {
        let by_ref = if matches!(self.peek_kind(), TokenKind::Ref | TokenKind::In) {
            self.advance();
            true
        } else {
            false
        };
        let mutable = if matches!(self.peek_kind(), TokenKind::Mut) {
            self.advance();
            true
        } else {
            false
        };

        let (first, _) = self.expect_ident("Se esperaba nombre de parámetro")?;
        if matches!(self.peek_kind(), TokenKind::LParen) && !by_ref && !mutable {
            self.advance();
            let inner = self.parse_param_pattern()?;
            self.expect(TokenKind::RParen, "Se esperaba ')' en patrón de extractor")?;
            Ok(ParamPattern::TupleStruct {
                path: vec![first],
                inner: Box::new(inner),
            })
        } else {
            Ok(ParamPattern::Ident {
                name: first,
                by_ref,
                mutable,
            })
        }
    }

    fn parse_type(&mut self) -> Result<Spanned<TypeExpr>, CompileError> {
        let start = self.peek().span;

        if matches!(self.peek_kind(), TokenKind::LParen) {
            self.advance();
            if matches!(self.peek_kind(), TokenKind::RParen) {
                let end = self.advance().span;
                return Ok(Spanned::new(TypeExpr::Unit, start.merge(end)));
            }
            let mut elems = Vec::new();
            loop {
                elems.push(self.parse_type()?);
                if matches!(self.peek_kind(), TokenKind::Comma) {
                    self.advance();
                    if matches!(self.peek_kind(), TokenKind::RParen) {
                        break;
                    }
                } else {
                    break;
                }
            }
            let end = self.expect(TokenKind::RParen, "Se esperaba ')' cerrando tupla de tipos")?.span;
            return Ok(Spanned::new(TypeExpr::Tuple(elems), start.merge(end)));
        }

        let (first, mut end) = self.expect_ident("Se esperaba un tipo")?;
        let mut path = vec![first];
        while matches!(self.peek_kind(), TokenKind::ColonColon) {
            self.advance();
            let (seg, seg_span) = self.expect_ident("Se esperaba segmento de tipo tras '::'")?;
            end = seg_span;
            path.push(seg);
        }

        let mut generics = Vec::new();
        if matches!(self.peek_kind(), TokenKind::LBracket) {
            self.advance();
            while !matches!(self.peek_kind(), TokenKind::RBracket | TokenKind::Eof) {
                generics.push(self.parse_type()?);
                if matches!(self.peek_kind(), TokenKind::Comma) {
                    self.advance();
                } else {
                    break;
                }
            }
            end = self
                .expect(TokenKind::RBracket, "Se esperaba ']' cerrando genéricos")?
                .span;
        }

        let mut ty = Spanned::new(
            TypeExpr::Named { path, generics },
            start.merge(end),
        );
        while matches!(self.peek_kind(), TokenKind::Question) {
            let q = self.advance();
            let span = ty.span.merge(q.span);
            ty = Spanned::new(
                TypeExpr::Named {
                    path: vec!["Option".to_string()],
                    generics: vec![ty],
                },
                span,
            );
        }
        Ok(ty)
    }

    fn parse_block(&mut self) -> Result<Block, CompileError> {
        self.expect(TokenKind::LBrace, "Se esperaba '{'")?;
        self.skip_newlines();
        let mut stmts = Vec::new();
        while !matches!(self.peek_kind(), TokenKind::RBrace | TokenKind::Eof) {
            stmts.push(self.parse_stmt()?);
            self.skip_newlines();
        }
        self.expect(TokenKind::RBrace, "Se esperaba '}'")?;
        Ok(stmts)
    }

    fn parse_stmt(&mut self) -> Result<Spanned<Stmt>, CompileError> {
        let start = self.peek().span;
        match self.peek_kind() {
            TokenKind::Let => {
                self.advance();
                let mutable = if matches!(self.peek_kind(), TokenKind::Mut) {
                    self.advance();
                    true
                } else {
                    false
                };
                let (name, _) = self.expect_ident("Se esperaba nombre de variable tras 'let'")?;
                let ty = if matches!(self.peek_kind(), TokenKind::Colon) {
                    self.advance();
                    Some(self.parse_type()?)
                } else {
                    None
                };
                self.expect(TokenKind::Eq, "Se esperaba '=' en sentencia 'let'")?;
                let value = self.parse_expr(true)?;
                let span = start.merge(value.span);
                self.eat_stmt_end()?;
                Ok(Spanned::new(
                    Stmt::Let {
                        name,
                        mutable,
                        ty,
                        value,
                    },
                    span,
                ))
            }
            TokenKind::Return => {
                self.advance();
                if matches!(
                    self.peek_kind(),
                    TokenKind::Newline | TokenKind::Semicolon | TokenKind::RBrace | TokenKind::Eof
                ) {
                    self.eat_stmt_end()?;
                    Ok(Spanned::new(Stmt::Return(None), start))
                } else {
                    let expr = self.parse_expr(true)?;
                    let span = start.merge(expr.span);
                    self.eat_stmt_end()?;
                    Ok(Spanned::new(Stmt::Return(Some(expr)), span))
                }
            }
            TokenKind::If => {
                self.advance();
                let condition = self.parse_expr(false)?;
                let then_block = self.parse_block()?;
                let else_block = if matches!(self.peek_kind(), TokenKind::Else) {
                    self.advance();
                    if matches!(self.peek_kind(), TokenKind::If) {
                        let nested = self.parse_stmt()?;
                        Some(vec![nested])
                    } else {
                        Some(self.parse_block()?)
                    }
                } else {
                    None
                };
                let end = self.tokens[self.pos.saturating_sub(1)].span;
                Ok(Spanned::new(
                    Stmt::If {
                        condition,
                        then_block,
                        else_block,
                    },
                    start.merge(end),
                ))
            }
            TokenKind::While => {
                self.advance();
                let condition = self.parse_expr(false)?;
                let body = self.parse_block()?;
                let end = self.tokens[self.pos.saturating_sub(1)].span;
                Ok(Spanned::new(
                    Stmt::While { condition, body },
                    start.merge(end),
                ))
            }
            TokenKind::For => {
                self.advance();
                let (var, _) = self.expect_ident("Se esperaba variable de iteración tras 'for'")?;
                self.expect(TokenKind::In, "Se esperaba 'in' en bucle 'for'")?;
                let iter = self.parse_expr(false)?;
                let body = self.parse_block()?;
                let end = self.tokens[self.pos.saturating_sub(1)].span;
                Ok(Spanned::new(
                    Stmt::For { var, iter, body },
                    start.merge(end),
                ))
            }
            TokenKind::Match => {
                self.advance();
                let scrutinee = self.parse_expr(false)?;
                self.expect(TokenKind::LBrace, "Se esperaba '{' en bloque match")?;
                self.skip_newlines();
                let mut arms = Vec::new();
                while !matches!(self.peek_kind(), TokenKind::RBrace | TokenKind::Eof) {
                    let pattern = self.parse_match_pattern()?;
                    self.expect(TokenKind::FatArrow, "Se esperaba '=>' en brazo de match")?;
                    let body = if matches!(self.peek_kind(), TokenKind::LBrace) {
                        MatchBody::Block(self.parse_block()?)
                    } else if matches!(self.peek_kind(), TokenKind::Return) {
                        self.advance();
                        if matches!(
                            self.peek_kind(),
                            TokenKind::Newline | TokenKind::Comma | TokenKind::RBrace | TokenKind::Eof
                        ) {
                            MatchBody::Return(None)
                        } else {
                            MatchBody::Return(Some(self.parse_expr(true)?))
                        }
                    } else {
                        MatchBody::Expr(self.parse_expr(true)?)
                    };
                    if matches!(self.peek_kind(), TokenKind::Comma) {
                        self.advance();
                    }
                    self.skip_newlines();
                    arms.push(MatchArm { pattern, body });
                }
                let close = self.expect(TokenKind::RBrace, "Se esperaba '}' cerrando match")?;
                Ok(Spanned::new(
                    Stmt::Match { scrutinee, arms },
                    start.merge(close.span),
                ))
            }
            _ => {
                let expr = self.parse_expr(true)?;
                let span = expr.span;
                self.eat_stmt_end()?;
                Ok(Spanned::new(Stmt::Expr(expr), span))
            }
        }
    }

    fn parse_expr(&mut self, allow_struct: bool) -> Result<Spanned<Expr>, CompileError> {
        self.parse_expr_bp(0, allow_struct)
    }

    fn parse_expr_bp(&mut self, min_bp: u8, allow_struct: bool) -> Result<Spanned<Expr>, CompileError> {
        let mut lhs = self.parse_prefix(allow_struct)?;

        loop {
            // Permitir encadenamiento multilínea con '.' (ej. `.filter(...)\n .all(...)`)
            if matches!(self.peek_kind(), TokenKind::Newline)
                && matches!(self.peek_next_kind(), Some(TokenKind::Dot))
            {
                self.advance();
            }

            // Operadores postfijos
            match self.peek_kind() {
                TokenKind::Question => {
                    let q = self.advance();
                    let span = lhs.span.merge(q.span);
                    lhs = Spanned::new(Expr::Try(Box::new(lhs)), span);
                    continue;
                }
                TokenKind::Dot => {
                    self.advance();
                    if matches!(self.peek_kind(), TokenKind::Await) {
                        let aw = self.advance();
                        let span = lhs.span.merge(aw.span);
                        lhs = Spanned::new(Expr::Await(Box::new(lhs)), span);
                        continue;
                    }
                    let (field, field_span) =
                        self.expect_ident("Se esperaba campo o método tras '.'")?;
                    if matches!(self.peek_kind(), TokenKind::LParen) {
                        let (args, end_span) = self.parse_arg_list()?;
                        let span = lhs.span.merge(end_span);
                        lhs = Spanned::new(
                            Expr::MethodCall {
                                receiver: Box::new(lhs),
                                method: field,
                                args,
                            },
                            span,
                        );
                    } else {
                        let span = lhs.span.merge(field_span);
                        lhs = Spanned::new(
                            Expr::Field {
                                receiver: Box::new(lhs),
                                field,
                            },
                            span,
                        );
                    }
                    continue;
                }
                TokenKind::LParen => {
                    let (args, end_span) = self.parse_arg_list()?;
                    let span = lhs.span.merge(end_span);
                    lhs = Spanned::new(
                        Expr::Call {
                            callee: Box::new(lhs),
                            args,
                        },
                        span,
                    );
                    continue;
                }
                TokenKind::LBracket => {
                    self.advance();
                    let index = self.parse_expr(true)?;
                    let close = self.expect(TokenKind::RBracket, "Se esperaba ']' cerrando índice")?;
                    let span = lhs.span.merge(close.span);
                    lhs = Spanned::new(
                        Expr::Index {
                            target: Box::new(lhs),
                            index: Box::new(index),
                        },
                        span,
                    );
                    continue;
                }
                _ => {}
            }

            let Some((op, l_bp, r_bp)) = infix_binding_power(self.peek_kind()) else {
                break;
            };

            if l_bp < min_bp {
                break;
            }

            self.advance();
            let rhs = self.parse_expr_bp(r_bp, allow_struct)?;
            let span = lhs.span.merge(rhs.span);
            lhs = Spanned::new(
                Expr::Binary {
                    left: Box::new(lhs),
                    op,
                    right: Box::new(rhs),
                },
                span,
            );
        }

        Ok(lhs)
    }

    fn parse_prefix(&mut self, allow_struct: bool) -> Result<Spanned<Expr>, CompileError> {
        let tok = self.peek().clone();
        match tok.kind {
            TokenKind::Int(v) => {
                self.advance();
                Ok(Spanned::new(Expr::Int(v), tok.span))
            }
            TokenKind::Float(v) => {
                self.advance();
                Ok(Spanned::new(Expr::Float(v), tok.span))
            }
            TokenKind::Str(s) => {
                self.advance();
                Ok(Spanned::new(Expr::Str(s), tok.span))
            }
            TokenKind::FStr(s) => {
                self.advance();
                Ok(Spanned::new(Expr::FStr(s), tok.span))
            }
            TokenKind::True => {
                self.advance();
                Ok(Spanned::new(Expr::Bool(true), tok.span))
            }
            TokenKind::False => {
                self.advance();
                Ok(Spanned::new(Expr::Bool(false), tok.span))
            }
            TokenKind::Not => {
                self.advance();
                let rhs = self.parse_expr_bp(9, allow_struct)?;
                let span = tok.span.merge(rhs.span);
                Ok(Spanned::new(
                    Expr::Unary {
                        op: UnaryOp::Not,
                        expr: Box::new(rhs),
                    },
                    span,
                ))
            }
            TokenKind::Ref => {
                self.advance();
                let rhs = self.parse_expr_bp(9, allow_struct)?;
                let span = tok.span.merge(rhs.span);
                Ok(Spanned::new(Expr::Ref(Box::new(rhs)), span))
            }
            TokenKind::Minus => {
                self.advance();
                let rhs = self.parse_expr_bp(9, allow_struct)?;
                let span = tok.span.merge(rhs.span);
                Ok(Spanned::new(
                    Expr::Unary {
                        op: UnaryOp::Neg,
                        expr: Box::new(rhs),
                    },
                    span,
                ))
            }
            TokenKind::LBracket => {
                self.advance();
                let mut elems = Vec::new();
                while !matches!(self.peek_kind(), TokenKind::RBracket | TokenKind::Eof) {
                    elems.push(self.parse_expr(true)?);
                    if matches!(self.peek_kind(), TokenKind::Comma) {
                        self.advance();
                    } else {
                        break;
                    }
                }
                let close = self.expect(TokenKind::RBracket, "Se esperaba ']' cerrando lista")?;
                Ok(Spanned::new(Expr::List(elems), tok.span.merge(close.span)))
            }
            TokenKind::LParen => {
                self.advance();
                if matches!(self.peek_kind(), TokenKind::RParen) {
                    let close = self.advance();
                    return Ok(Spanned::new(Expr::Unit, tok.span.merge(close.span)));
                }
                let first = self.parse_expr(true)?;
                if matches!(self.peek_kind(), TokenKind::Comma) {
                    let mut elems = vec![first];
                    while matches!(self.peek_kind(), TokenKind::Comma) {
                        self.advance();
                        if matches!(self.peek_kind(), TokenKind::RParen) {
                            break;
                        }
                        elems.push(self.parse_expr(true)?);
                    }
                    let close = self.expect(TokenKind::RParen, "Se esperaba ')' cerrando tupla")?;
                    Ok(Spanned::new(Expr::Tuple(elems), tok.span.merge(close.span)))
                } else {
                    self.expect(TokenKind::RParen, "Se esperaba ')'")?;
                    Ok(first)
                }
            }
            TokenKind::Pipe => {
                self.advance();
                let mut params = Vec::new();
                while !matches!(self.peek_kind(), TokenKind::Pipe | TokenKind::Eof) {
                    let (p, _) = self.expect_ident("Se esperaba parámetro de cierre")?;
                    params.push(p);
                    if matches!(self.peek_kind(), TokenKind::Comma) {
                        self.advance();
                    } else {
                        break;
                    }
                }
                self.expect(TokenKind::Pipe, "Se esperaba '|' cerrando parámetros de cierre")?;
                let body = self.parse_expr(allow_struct)?;
                let span = tok.span.merge(body.span);
                Ok(Spanned::new(
                    Expr::Closure {
                        params,
                        body: Box::new(body),
                    },
                    span,
                ))
            }
            TokenKind::Ident(first) => {
                self.advance();
                let mut end = tok.span;
                let mut path = vec![first];
                while matches!(self.peek_kind(), TokenKind::ColonColon) {
                    self.advance();
                    let (seg, seg_span) =
                        self.expect_ident("Se esperaba identificador tras '::'")?;
                    end = seg_span;
                    path.push(seg);
                }

                if allow_struct && matches!(self.peek_kind(), TokenKind::LBrace) {
                    return self.parse_struct_init(path, tok.span);
                }

                let expr = if path.len() == 1 {
                    Expr::Ident(path.into_iter().next().unwrap())
                } else {
                    Expr::Path(path)
                };
                Ok(Spanned::new(expr, tok.span.merge(end)))
            }
            _ => Err(self.error_here("Expresión inesperada")),
        }
    }

    fn parse_struct_init(
        &mut self,
        path: Vec<String>,
        start: Span,
    ) -> Result<Spanned<Expr>, CompileError> {
        self.advance(); // '{'
        self.skip_newlines();
        let mut fields = Vec::new();
        let mut spread = None;

        while !matches!(self.peek_kind(), TokenKind::RBrace | TokenKind::Eof) {
            if matches!(self.peek_kind(), TokenKind::DotDot) {
                self.advance();
                spread = Some(Box::new(self.parse_expr(true)?));
                self.skip_newlines();
                break;
            }
            let (name, _) = self.expect_ident("Se esperaba nombre de campo en literal struct")?;
            self.expect(TokenKind::Colon, "Se esperaba ':' en inicialización de campo")?;
            let value = self.parse_expr(true)?;
            fields.push(StructFieldInit { name, value });

            if matches!(self.peek_kind(), TokenKind::Comma) {
                self.advance();
            }
            self.skip_newlines();
        }

        let end = self
            .expect(TokenKind::RBrace, "Se esperaba '}' cerrando literal struct")?
            .span;

        Ok(Spanned::new(
            Expr::StructInit {
                path,
                fields,
                spread,
            },
            start.merge(end),
        ))
    }

    fn parse_match_pattern(&mut self) -> Result<String, CompileError> {
        let mut out = String::new();
        let mut depth = 0usize;
        while !matches!(self.peek_kind(), TokenKind::Eof) {
            if depth == 0 && matches!(self.peek_kind(), TokenKind::FatArrow) {
                break;
            }
            let tok = self.advance();
            match tok.kind {
                TokenKind::Ident(s) => out.push_str(&s),
                TokenKind::Int(v) => out.push_str(&v.to_string()),
                TokenKind::Float(v) => out.push_str(&v.to_string()),
                TokenKind::Str(s) => out.push_str(&format!("{s:?}")),
                TokenKind::True => out.push_str("true"),
                TokenKind::False => out.push_str("false"),
                TokenKind::Dot | TokenKind::ColonColon => out.push_str("::"),
                TokenKind::LParen => {
                    depth += 1;
                    out.push('(');
                }
                TokenKind::RParen => {
                    depth = depth.saturating_sub(1);
                    out.push(')');
                }
                TokenKind::LBrace => {
                    depth += 1;
                    out.push_str(" { ");
                }
                TokenKind::RBrace => {
                    depth = depth.saturating_sub(1);
                    out.push_str(" }");
                }
                TokenKind::Comma => out.push_str(", "),
                TokenKind::Colon => out.push_str(": "),
                TokenKind::Pipe => out.push_str(" | "),
                _ => return Err(self.error_here("Token inesperado en patrón de match")),
            }
        }
        if out.trim().is_empty() {
            return Err(self.error_here("Patrón de match vacío"));
        }
        Ok(out)
    }

    fn parse_arg_list(&mut self) -> Result<(Vec<Spanned<Expr>>, Span), CompileError> {
        self.advance(); // '('
        let mut args = Vec::new();
        while !matches!(self.peek_kind(), TokenKind::RParen | TokenKind::Eof) {
            args.push(self.parse_expr(true)?);
            if matches!(self.peek_kind(), TokenKind::Comma) {
                self.advance();
            } else {
                break;
            }
        }
        let close = self.expect(TokenKind::RParen, "Se esperaba ')' cerrando argumentos")?;
        Ok((args, close.span))
    }
}

fn infix_binding_power(kind: &TokenKind) -> Option<(BinaryOp, u8, u8)> {
    Some(match kind {
        TokenKind::QuestionQuestion => (BinaryOp::NullCoalesce, 1, 2),
        TokenKind::Or => (BinaryOp::Or, 3, 4),
        TokenKind::And => (BinaryOp::And, 5, 6),
        TokenKind::EqEq => (BinaryOp::Eq, 7, 8),
        TokenKind::NotEq => (BinaryOp::NotEq, 7, 8),
        TokenKind::Lt => (BinaryOp::Lt, 7, 8),
        TokenKind::LtEq => (BinaryOp::LtEq, 7, 8),
        TokenKind::Gt => (BinaryOp::Gt, 7, 8),
        TokenKind::GtEq => (BinaryOp::GtEq, 7, 8),
        TokenKind::Plus => (BinaryOp::Add, 9, 10),
        TokenKind::Minus => (BinaryOp::Sub, 9, 10),
        TokenKind::Star => (BinaryOp::Mul, 11, 12),
        TokenKind::Slash => (BinaryOp::Div, 11, 12),
        TokenKind::Percent => (BinaryOp::Mod, 11, 12),
        _ => return None,
    })
}

fn extract_rule_for_field(expr: &Expr) -> Option<String> {
    match expr {
        Expr::MethodCall { receiver, .. } => extract_rule_for_field(&receiver.node),
        Expr::Call { callee, args } => {
            if matches!(&callee.node, Expr::Ident(name) if name == "rule_for") && args.len() == 1 {
                match &args[0].node {
                    Expr::Ident(field) | Expr::Str(field) => Some(field.clone()),
                    _ => None,
                }
            } else {
                None
            }
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use crate::parse_source;

    #[test]
    fn parses_tasks_api_example_end_to_end() {
        let src = include_str!("../../../examples/tasks_api/src/main.fr");
        let program = parse_source(src).expect("main.fr debería parsearse sin errores");
        assert!(program.items.len() >= 6);
    }

    #[test]
    fn reports_parse_error_with_line_and_column() {
        let err = parse_source("struct User {\n  id int\n}").unwrap_err();
        let msg = err.to_string();
        assert!(msg.contains("línea 2"));
    }
}
