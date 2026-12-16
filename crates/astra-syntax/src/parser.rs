//! Recursive-descent parser with Pratt expression parsing.
//!
//! The parser consumes the lexer's complete token stream but keeps that stream
//! unchanged in `ParseResult`, preserving comments and formatting trivia.

use astra_diagnostics::{Diagnostic, Span};

use crate::ast::{
    Argument, BinaryOperator, Block, Constant, EnumDecl, EnumPayload, EnumVariant, Expr,
    ExternDecl, ExternFunction, ExternParameter, FieldDecl, Function, FunctionSignature,
    GenericParameter, ImplDecl, Item, LambdaParameter, MatchArm, Module, Parameter, Pattern,
    Statement, TestDecl, TraitBound, TraitDecl, TypeDecl, TypeKind, TypeSyntax, UseDecl,
};
use crate::lexer::{Keyword, LexResult, Punct, StringKind, Token, TokenKind, TriviaKind, lex};

const PREC_PIPE: u8 = 10;
const PREC_OR: u8 = 20;
const PREC_AND: u8 = 30;
const PREC_EQUALITY: u8 = 40;
const PREC_COMPARISON: u8 = 50;
const PREC_RANGE: u8 = 60;
const PREC_ADDITIVE: u8 = 70;
const PREC_MULTIPLICATIVE: u8 = 80;
const PREC_UNARY: u8 = 90;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ParseResult {
    pub module: Module,
    /// Original tokens, including every trivia token, for lossless formatting.
    pub tokens: Vec<Token>,
    pub diagnostics: Vec<Diagnostic>,
}

/// Parses one complete Astra source file.
/// Parses one standalone expression fragment, used by string interpolation.
#[must_use]
pub fn parse_expression_fragment(source: &str) -> (Option<Expr>, Vec<Diagnostic>) {
    parse_expression_fragment_at(source, 0)
}

fn parse_expression_fragment_at(source: &str, offset: usize) -> (Option<Expr>, Vec<Diagnostic>) {
    let padded = format!("{}{}", " ".repeat(offset), source);
    let LexResult {
        tokens,
        mut diagnostics,
    } = lex(&padded);
    let mut parser = Parser::new(&padded, &tokens);
    let expression = parser.parse_expression(0);
    parser.skip_all_trivia();
    if !parser.at_eof() {
        parser.diagnostics.push(Diagnostic::error(
            "E0103",
            "unexpected tokens after interpolated expression",
            parser.current_span(),
        ));
    }
    diagnostics.extend(parser.diagnostics);
    (expression, diagnostics)
}

pub fn parse(source: &str) -> ParseResult {
    let LexResult {
        tokens,
        diagnostics: mut lexical_diagnostics,
    } = lex(source);
    let mut parser = Parser::new(source, &tokens);
    let module = parser.parse_module();
    lexical_diagnostics.extend(parser.diagnostics);
    ParseResult {
        module,
        tokens,
        diagnostics: lexical_diagnostics,
    }
}

struct Parser<'source, 'tokens> {
    source: &'source str,
    tokens: &'tokens [Token],
    cursor: usize,
    diagnostics: Vec<Diagnostic>,
    suppress_lambda: bool,
}

fn parse_interpolated_parts(
    lexeme: &str,
    span: Span,
) -> Result<Option<Vec<crate::ast::StringPart>>, Diagnostic> {
    let content = lexeme.get(1..lexeme.len().saturating_sub(1)).unwrap_or("");
    if !content.contains('{') && !content.contains('}') {
        return Ok(None);
    }
    let mut parts = Vec::new();
    let mut text = String::new();
    let mut chars = content.char_indices().peekable();
    let mut has_interpolation_syntax = false;
    while let Some((index, ch)) = chars.next() {
        if ch == '{' {
            if chars.peek().is_some_and(|(_, next)| *next == '{') {
                chars.next();
                text.push('{');
                has_interpolation_syntax = true;
                continue;
            }
            if !text.is_empty() {
                parts.push(crate::ast::StringPart::Text(std::mem::take(&mut text)));
            }
            let expression_start = index + 1;
            let suffix = &content[expression_start..];
            // Normalize escaped quote delimiters inside interpolation expressions
            // while preserving byte offsets for diagnostics and source spans.
            let mut normalized_bytes = suffix.as_bytes().to_vec();
            let mut inside_embedded_string = false;
            let mut index = 0;
            while index + 1 < normalized_bytes.len() {
                if normalized_bytes[index] == b'\\' && normalized_bytes[index + 1] == b'"' {
                    if inside_embedded_string {
                        normalized_bytes[index] = b'"';
                        normalized_bytes[index + 1] = b' ';
                    } else {
                        normalized_bytes[index] = b' ';
                        normalized_bytes[index + 1] = b'"';
                    }
                    inside_embedded_string = !inside_embedded_string;
                    index += 2;
                } else {
                    index += 1;
                }
            }
            let normalized_suffix =
                String::from_utf8(normalized_bytes).expect("quote normalization preserves UTF-8");
            let LexResult { tokens, .. } = lex(&normalized_suffix);
            let mut brace_depth = 0usize;
            let mut expression_end = None;
            for token in tokens {
                match token.kind {
                    TokenKind::Punct(Punct::LBrace) => brace_depth += 1,
                    TokenKind::Punct(Punct::RBrace) if brace_depth == 0 => {
                        expression_end = Some(token.span.start);
                        break;
                    }
                    TokenKind::Punct(Punct::RBrace) => brace_depth -= 1,
                    TokenKind::Eof => break,
                    _ => {}
                }
            }
            let Some(expression_end) = expression_end else {
                return Err(Diagnostic::error(
                    "E0130",
                    "unterminated string interpolation; expected `}`",
                    span,
                ));
            };
            let expression_source = &normalized_suffix[..expression_end];
            let absolute_offset = span.start + 1 + expression_start;
            let (expression, diagnostics) =
                parse_expression_fragment_at(expression_source, absolute_offset);
            if let Some(diagnostic) = diagnostics.into_iter().next() {
                return Err(Diagnostic::error(
                    "E0132",
                    format!(
                        "invalid string interpolation expression: {}",
                        diagnostic.message
                    ),
                    span,
                ));
            }
            let Some(expression) = expression else {
                return Err(Diagnostic::error(
                    "E0130",
                    "expected an expression inside string interpolation",
                    span,
                ));
            };
            parts.push(crate::ast::StringPart::Expression(expression));
            has_interpolation_syntax = true;
            // Consume through the matching closing brace. The cursor is byte-based,
            // while char_indices keeps all subsequent slicing on UTF-8 boundaries.
            let consumed_end = expression_start + expression_end;
            while chars
                .peek()
                .is_some_and(|(offset, _)| *offset < consumed_end)
            {
                chars.next();
            }
            let Some((_, closing)) = chars.next() else {
                return Err(Diagnostic::error(
                    "E0130",
                    "unterminated string interpolation; expected `}`",
                    span,
                ));
            };
            debug_assert_eq!(closing, '}');
        } else if ch == '}' {
            if chars.peek().is_some_and(|(_, next)| *next == '}') {
                chars.next();
                text.push('}');
                has_interpolation_syntax = true;
            } else {
                return Err(Diagnostic::error(
                    "E0131",
                    "unmatched `}` in interpolated string; use `}}` for a literal brace",
                    span,
                ));
            }
        } else {
            text.push(ch);
        }
    }
    if !text.is_empty() {
        parts.push(crate::ast::StringPart::Text(text));
    }
    Ok(has_interpolation_syntax.then_some(parts))
}

impl<'source, 'tokens> Parser<'source, 'tokens> {
    fn new(source: &'source str, tokens: &'tokens [Token]) -> Self {
        Self {
            source,
            tokens,
            cursor: 0,
            diagnostics: Vec::new(),
            suppress_lambda: false,
        }
    }

    fn parse_module(&mut self) -> Module {
        let mut items = Vec::new();
        let start = 0;
        while !self.at_eof() {
            self.skip_all_trivia();
            if self.at_eof() {
                break;
            }
            let before = self.cursor;
            let is_public = self.eat_keyword(Keyword::Pub).is_some();
            let item = if self.at_keyword(Keyword::Fn) {
                self.parse_function(is_public).map(Item::Function)
            } else if self.at_keyword(Keyword::Const) {
                self.parse_constant().map(Item::Constant)
            } else if self.at_keyword(Keyword::Type) {
                self.parse_type_declaration(is_public).map(Item::Type)
            } else if self.at_keyword(Keyword::Enum) {
                self.parse_enum_declaration(is_public).map(Item::Enum)
            } else if self.at_keyword(Keyword::Trait) {
                self.parse_trait_declaration(is_public).map(Item::Trait)
            } else if self.at_keyword(Keyword::Impl) {
                self.parse_impl_declaration(is_public).map(Item::Impl)
            } else if self.at_keyword(Keyword::Use) {
                self.parse_use_declaration(is_public).map(Item::Use)
            } else if self.at_keyword(Keyword::Extern) {
                self.parse_extern_declaration(is_public).map(Item::Extern)
            } else if self.at_keyword(Keyword::Test) {
                if is_public {
                    self.error_here("E0104", "test declarations cannot be public");
                }
                self.parse_test().map(Item::Test)
            } else {
                self.error_here("E0101", "expected a supported module declaration");
                None
            };
            if let Some(item) = item {
                items.push(item);
            }
            if self.cursor == before {
                self.bump();
            }
            self.recover_module_item();
        }
        Module {
            items,
            span: Span::new(start, self.source.len()),
        }
    }

    fn parse_type_declaration(&mut self, is_public: bool) -> Option<TypeDecl> {
        let start = self
            .expect_keyword(
                Keyword::Type,
                "expected `type` to start a record declaration",
            )?
            .span
            .start;
        let (name, _) = self.expect_identifier("expected a record name")?;
        let generics = self.parse_generic_parameters();
        self.expect_punct(Punct::LBrace, "expected `{` after record name")?;
        let mut fields = Vec::new();
        loop {
            self.skip_all_trivia();
            if self.at_punct(Punct::RBrace) || self.at_eof() {
                break;
            }
            fields.push(self.parse_field_declaration()?);
            self.skip_all_trivia();
            let _ = self.eat_punct(Punct::Comma);
        }
        let end = self
            .expect_punct(Punct::RBrace, "expected `}` after record fields")?
            .span
            .end;
        Some(TypeDecl {
            is_public,
            name,
            generics,
            fields,
            span: Span::new(start, end),
        })
    }

    fn parse_field_declaration(&mut self) -> Option<FieldDecl> {
        let start = self.current_span().start;
        let (name, name_span) = self.expect_identifier("expected a field name")?;
        self.expect_punct(Punct::Colon, "expected `:` after field name")?;
        let ty = self.parse_type()?;
        let default = if self.eat_punct(Punct::Eq).is_some() {
            Some(self.parse_expression(0)?)
        } else {
            None
        };
        let end = default
            .as_ref()
            .map_or(ty.span.end, |value| value.span().end)
            .max(name_span.end);
        Some(FieldDecl {
            name,
            ty,
            default,
            span: Span::new(start, end),
        })
    }

    fn parse_enum_declaration(&mut self, is_public: bool) -> Option<EnumDecl> {
        let start = self
            .expect_keyword(
                Keyword::Enum,
                "expected `enum` to start an enum declaration",
            )?
            .span
            .start;
        let (name, _) = self.expect_identifier("expected an enum name")?;
        let generics = self.parse_generic_parameters();
        self.expect_punct(Punct::LBrace, "expected `{` after enum name")?;
        let mut variants = Vec::new();
        loop {
            self.skip_all_trivia();
            if self.at_punct(Punct::RBrace) || self.at_eof() {
                break;
            }
            let variant_start = self.current_span().start;
            let (variant_name, variant_name_span) =
                self.expect_identifier("expected an enum variant")?;
            let mut payload = Vec::new();
            let mut end = variant_name_span.end;
            if self.eat_punct(Punct::LParen).is_some() {
                self.skip_all_trivia();
                if !self.at_punct(Punct::RParen) {
                    let named = self.identifier_followed_by_colon();
                    loop {
                        if named {
                            let field = self.parse_field_declaration()?;
                            payload.push(EnumPayload::Named(field));
                        } else {
                            let ty = self.parse_type()?;
                            payload.push(EnumPayload::Positional(ty));
                        }
                        self.skip_all_trivia();
                        if self.eat_punct(Punct::Comma).is_none() {
                            break;
                        }
                        self.skip_all_trivia();
                        if self.at_punct(Punct::RParen) {
                            break;
                        }
                    }
                }
                end = self
                    .expect_punct(Punct::RParen, "expected `)` after enum payload")?
                    .span
                    .end;
            }
            variants.push(EnumVariant {
                name: variant_name,
                payload,
                span: Span::new(variant_start, end),
            });
            self.skip_all_trivia();
            let _ = self.eat_punct(Punct::Comma);
        }
        let end = self
            .expect_punct(Punct::RBrace, "expected `}` after enum variants")?
            .span
            .end;
        Some(EnumDecl {
            is_public,
            name,
            generics,
            variants,
            span: Span::new(start, end),
        })
    }

    fn identifier_followed_by_colon(&self) -> bool {
        let mut index = self.cursor;
        if !matches!(
            self.tokens.get(index).map(|token| &token.kind),
            Some(TokenKind::Identifier(_))
        ) {
            return false;
        }
        index += 1;
        while self
            .tokens
            .get(index)
            .is_some_and(|token| matches!(token.kind, TokenKind::Trivia(_)))
        {
            index += 1;
        }
        matches!(
            self.tokens.get(index).map(|token| &token.kind),
            Some(TokenKind::Punct(Punct::Colon))
        )
    }

    fn parse_trait_declaration(&mut self, is_public: bool) -> Option<TraitDecl> {
        let start = self
            .expect_keyword(
                Keyword::Trait,
                "expected `trait` to start a trait declaration",
            )?
            .span
            .start;
        let (name, _) = self.expect_identifier("expected a trait name")?;
        let generics = self.parse_generic_parameters();
        self.expect_punct(Punct::LBrace, "expected `{` after trait name")?;
        let mut functions = Vec::new();
        loop {
            self.skip_all_trivia();
            if self.at_punct(Punct::RBrace) || self.at_eof() {
                break;
            }
            functions.push(self.parse_function_signature()?);
            self.skip_all_trivia();
        }
        let end = self
            .expect_punct(Punct::RBrace, "expected `}` after trait signatures")?
            .span
            .end;
        Some(TraitDecl {
            is_public,
            name,
            generics,
            functions,
            span: Span::new(start, end),
        })
    }

    fn parse_function_signature(&mut self) -> Option<FunctionSignature> {
        let start = self
            .expect_keyword(Keyword::Fn, "expected `fn` in trait signature")?
            .span
            .start;
        let (name, _) = self.expect_identifier("expected a trait method name")?;
        let generics = self.parse_generic_parameters();
        self.expect_punct(Punct::LParen, "expected `(` after method name")?;
        let mut parameters = Vec::new();
        self.skip_all_trivia();
        if !self.at_punct(Punct::RParen) {
            loop {
                let parameter_start = self.current_span().start;
                let inout = self.eat_keyword(Keyword::Inout).is_some();
                let (parameter_name, _) = self.expect_identifier("expected a parameter name")?;
                self.expect_punct(Punct::Colon, "expected `:` after parameter name")?;
                let ty = self.parse_type()?;
                let default = if self.eat_punct(Punct::Eq).is_some() {
                    Some(self.parse_expression(0)?)
                } else {
                    None
                };
                let end = default
                    .as_ref()
                    .map_or(ty.span.end, |value| value.span().end);
                parameters.push(Parameter {
                    name: parameter_name,
                    inout,
                    ty,
                    default,
                    span: Span::new(parameter_start, end),
                });
                self.skip_all_trivia();
                if self.eat_punct(Punct::Comma).is_none() {
                    break;
                }
                self.skip_all_trivia();
                if self.at_punct(Punct::RParen) {
                    break;
                }
            }
        }
        let close = self
            .expect_punct(Punct::RParen, "expected `)` after trait parameters")?
            .span
            .end;
        let return_type = if self.eat_punct(Punct::Arrow).is_some() {
            Some(self.parse_type()?)
        } else {
            None
        };
        let uses = self.parse_uses_clause();
        let end = self
            .tokens
            .get(self.cursor.saturating_sub(1))
            .map_or(close, |token| token.span.end);
        Some(FunctionSignature {
            name,
            generics,
            parameters,
            return_type,
            uses,
            span: Span::new(start, end.max(close)),
        })
    }

    fn parse_impl_declaration(&mut self, is_public: bool) -> Option<ImplDecl> {
        let start = self
            .expect_keyword(Keyword::Impl, "expected `impl` to start an implementation")?
            .span
            .start;
        let generics = self.parse_generic_parameters();
        let first_type = self.parse_type()?;
        let (trait_name, trait_arguments, target) = if self.eat_keyword(Keyword::For).is_some() {
            let (name, arguments) = match first_type.kind {
                TypeKind::Named { name, arguments } => (name, arguments),
                _ => {
                    self.error_here(
                        "E0120",
                        "the trait name in an impl header must be a named type",
                    );
                    return None;
                }
            };
            (Some(name), arguments, self.parse_type()?)
        } else {
            (None, Vec::new(), first_type)
        };
        self.expect_punct(Punct::LBrace, "expected `{` before implementation methods")?;
        let mut methods = Vec::new();
        loop {
            self.skip_all_trivia();
            if self.at_punct(Punct::RBrace) || self.at_eof() {
                break;
            }
            methods.push(self.parse_function(false)?);
            self.skip_all_trivia();
        }
        let end = self
            .expect_punct(Punct::RBrace, "expected `}` after implementation methods")?
            .span
            .end;
        Some(ImplDecl {
            is_public,
            generics,
            trait_name,
            trait_arguments,
            target,
            methods,
            span: Span::new(start, end),
        })
    }

    fn parse_use_declaration(&mut self, is_public: bool) -> Option<UseDecl> {
        let start = self
            .expect_keyword(Keyword::Use, "expected `use` to start an import")?
            .span
            .start;
        if matches!(self.kind(), Some(TokenKind::Identifier(name)) if name == "python") {
            self.bump();
            let library = self.expect_string_literal("expected a Python library string")?;
            self.expect_keyword(Keyword::As, "expected `as` after Python library")?;
            let (alias, _) = self.expect_identifier("expected an alias for the Python library")?;
            let end = self
                .tokens
                .get(self.cursor.saturating_sub(1))
                .map_or(start, |token| token.span.end);
            return Some(UseDecl {
                is_public,
                module_path: Vec::new(),
                python_library: Some(library),
                alias: Some(alias),
                span: Span::new(start, end),
            });
        }
        let (first, first_span) = self.expect_identifier("expected a module path after `use`")?;
        let mut module_path = vec![first];
        let mut end = first_span.end;
        while self.eat_punct(Punct::Dot).is_some() {
            let (segment, span) = self.expect_identifier("expected a module path segment")?;
            module_path.push(segment);
            end = span.end;
        }
        let alias = if self.eat_keyword(Keyword::As).is_some() {
            let (value, span) = self.expect_identifier("expected an import alias")?;
            end = span.end;
            Some(value)
        } else {
            None
        };
        Some(UseDecl {
            is_public,
            module_path,
            python_library: None,
            alias,
            span: Span::new(start, end),
        })
    }

    fn parse_extern_declaration(&mut self, is_public: bool) -> Option<ExternDecl> {
        let start = self
            .expect_keyword(
                Keyword::Extern,
                "expected `extern` to start an external block",
            )?
            .span
            .start;
        let library = self.expect_string_literal("expected an external library string")?;
        let link = if matches!(self.kind(), Some(TokenKind::Identifier(name)) if name == "link") {
            self.bump();
            Some(self.expect_string_literal("expected a link name string")?)
        } else {
            None
        };
        self.expect_punct(
            Punct::LBrace,
            "expected `{` before external function declarations",
        )?;
        let mut functions = Vec::new();
        loop {
            self.skip_all_trivia();
            if self.at_punct(Punct::RBrace) || self.at_eof() {
                break;
            }
            functions.push(self.parse_extern_function()?);
            self.skip_all_trivia();
        }
        let end = self
            .expect_punct(Punct::RBrace, "expected `}` after external functions")?
            .span
            .end;
        Some(ExternDecl {
            is_public,
            library,
            link,
            functions,
            span: Span::new(start, end),
        })
    }

    fn parse_extern_function(&mut self) -> Option<ExternFunction> {
        let start = self
            .expect_keyword(Keyword::Fn, "expected `fn` in external block")?
            .span
            .start;
        let (name, _) = self.expect_identifier("expected an external function name")?;
        self.expect_punct(Punct::LParen, "expected `(` after external function name")?;
        let mut parameters = Vec::new();
        self.skip_all_trivia();
        if !self.at_punct(Punct::RParen) {
            loop {
                let parameter_start = self.current_span().start;
                let (parameter_name, _) =
                    self.expect_identifier("expected an external parameter name")?;
                self.expect_punct(Punct::Colon, "expected `:` after external parameter name")?;
                let ty = self.parse_type()?;
                let end = ty.span.end;
                parameters.push(ExternParameter {
                    name: parameter_name,
                    ty,
                    span: Span::new(parameter_start, end),
                });
                self.skip_all_trivia();
                if self.eat_punct(Punct::Comma).is_none() {
                    break;
                }
                self.skip_all_trivia();
                if self.at_punct(Punct::RParen) {
                    break;
                }
            }
        }
        let close = self
            .expect_punct(Punct::RParen, "expected `)` after external parameters")?
            .span
            .end;
        let return_type = if self.eat_punct(Punct::Arrow).is_some() {
            Some(self.parse_type()?)
        } else {
            None
        };
        let end = return_type.as_ref().map_or(close, |ty| ty.span.end);
        Some(ExternFunction {
            name,
            parameters,
            return_type,
            span: Span::new(start, end),
        })
    }

    fn expect_string_literal(&mut self, message: &str) -> Option<String> {
        match self.bump_kind()? {
            TokenKind::StringLiteral { kind, lexeme } => {
                let (prefix, suffix) = match kind {
                    StringKind::Quoted => (1, 1),
                    StringKind::Raw => (2, 1),
                    StringKind::Multiline => (3, 3),
                };
                let content_end = lexeme.len().saturating_sub(suffix);
                let value = lexeme.get(prefix..content_end).unwrap_or(&lexeme);
                Some(value.to_owned())
            }
            _ => {
                self.error_previous("E0121", message);
                None
            }
        }
    }

    fn parse_function(&mut self, is_public: bool) -> Option<Function> {
        let start = self
            .expect_keyword(Keyword::Fn, "expected `fn` to start a function declaration")?
            .span
            .start;
        let (name, _) = self.expect_identifier("expected a function name")?;
        let generics = self.parse_generic_parameters();
        self.expect_punct(Punct::LParen, "expected `(` after function name")?;
        let mut parameters = Vec::new();
        self.skip_all_trivia();
        if !self.at_punct(Punct::RParen) {
            loop {
                let parameter_start = self.current_span().start;
                let inout = self.eat_keyword(Keyword::Inout).is_some();
                let (parameter_name, _) = self.expect_identifier("expected a parameter name")?;
                self.expect_punct(Punct::Colon, "expected `:` after parameter name")?;
                let ty = self.parse_type()?;
                let default = if self.eat_punct(Punct::Eq).is_some() {
                    Some(self.parse_expression(0)?)
                } else {
                    None
                };
                let end = default
                    .as_ref()
                    .map_or(ty.span.end, |value| value.span().end);
                parameters.push(Parameter {
                    name: parameter_name,
                    inout,
                    ty,
                    default,
                    span: Span::new(parameter_start, end),
                });
                self.skip_all_trivia();
                if self.eat_punct(Punct::Comma).is_none() {
                    break;
                }
                self.skip_all_trivia();
                if self.at_punct(Punct::RParen) {
                    break;
                }
            }
        }
        self.expect_punct(Punct::RParen, "expected `)` after parameters")?;
        let return_type = if self.eat_punct(Punct::Arrow).is_some() {
            Some(self.parse_type()?)
        } else {
            None
        };
        let uses = self.parse_uses_clause();
        let body = self.parse_block()?;
        Some(Function {
            is_public,
            name,
            generics,
            parameters,
            return_type,
            uses,
            span: Span::new(start, body.span.end),
            body,
        })
    }

    fn parse_constant(&mut self) -> Option<Constant> {
        let start = self
            .expect_keyword(
                Keyword::Const,
                "expected `const` to start a constant declaration",
            )?
            .span
            .start;
        let (name, name_span) = self.expect_identifier("expected a constant name")?;
        let annotation = if self.eat_punct(Punct::Colon).is_some() {
            Some(self.parse_type()?)
        } else {
            None
        };
        self.expect_punct(Punct::Eq, "expected `=` in constant declaration")?;
        let value = self.parse_expression(0)?;
        Some(Constant {
            name,
            annotation,
            span: Span::new(start, value.span().end.max(name_span.end)),
            value,
        })
    }

    fn parse_test(&mut self) -> Option<TestDecl> {
        let start = self
            .expect_keyword(Keyword::Test, "expected `test` to start a test declaration")?
            .span
            .start;
        let label = match self.bump_kind()? {
            TokenKind::StringLiteral { lexeme, .. } => {
                // Keep the full quoted spelling in the AST; decoding is a later pass.
                lexeme
            }
            _ => {
                self.error_previous("E0102", "expected a string label for the test");
                return None;
            }
        };
        let body = self.parse_block()?;
        Some(TestDecl {
            label,
            span: Span::new(start, body.span.end),
            body,
        })
    }

    fn parse_generic_parameters(&mut self) -> Vec<GenericParameter> {
        let mut generics = Vec::new();
        if self.eat_punct(Punct::Lt).is_none() {
            return generics;
        }
        loop {
            self.skip_all_trivia();
            let start = self.current_span().start;
            let Some((name, name_span)) = self.expect_identifier("expected a generic parameter")
            else {
                break;
            };
            let mut bounds = Vec::new();
            if self.eat_punct(Punct::Colon).is_some() {
                loop {
                    self.skip_all_trivia();
                    let bound_start = self.current_span().start;
                    let Some((mut bound, name_span)) =
                        self.expect_identifier("expected a trait bound")
                    else {
                        break;
                    };
                    while self.eat_punct(Punct::Dot).is_some() {
                        let Some((segment, _)) =
                            self.expect_identifier("expected a qualified trait bound segment")
                        else {
                            break;
                        };
                        bound.push('.');
                        bound.push_str(&segment);
                    }
                    let mut arguments = Vec::new();
                    if self.eat_punct(Punct::Lt).is_some() {
                        loop {
                            let Some(argument) = self.parse_type() else {
                                break;
                            };
                            arguments.push(argument);
                            self.skip_all_trivia();
                            if self.eat_punct(Punct::Comma).is_none() {
                                break;
                            }
                            self.skip_all_trivia();
                            if self.at_punct(Punct::Gt) {
                                break;
                            }
                        }
                        self.expect_punct(Punct::Gt, "expected `>` after trait bound arguments");
                    }
                    let end = self.previous_span().end.max(name_span.end);
                    bounds.push(TraitBound {
                        name: bound,
                        arguments,
                        span: Span::new(bound_start, end),
                    });
                    if self.eat_punct(Punct::Plus).is_none() {
                        break;
                    }
                }
            }
            generics.push(GenericParameter {
                name,
                bounds,
                span: Span::new(start, name_span.end),
            });
            self.skip_all_trivia();
            if self.eat_punct(Punct::Comma).is_none() {
                break;
            }
            if self.at_punct(Punct::Gt) {
                break;
            }
        }
        let _ = self.expect_punct(Punct::Gt, "expected `>` after generic parameters");
        generics
    }

    fn parse_uses_clause(&mut self) -> Vec<String> {
        if self.eat_keyword(Keyword::Uses).is_none() {
            return Vec::new();
        }
        let mut capabilities = Vec::new();
        loop {
            self.skip_all_trivia();
            let Some((first, _)) = self.expect_identifier("expected a capability name") else {
                break;
            };
            let mut path = first;
            while self.eat_punct(Punct::Dot).is_some() {
                let Some((segment, _)) =
                    self.expect_identifier("expected a capability path segment")
                else {
                    break;
                };
                path.push('.');
                path.push_str(&segment);
            }
            capabilities.push(path);
            if self.eat_punct(Punct::Comma).is_none() {
                break;
            }
        }
        capabilities
    }

    fn parse_type(&mut self) -> Option<TypeSyntax> {
        self.skip_all_trivia();
        let start = self.current_span().start;
        let kind = if self.eat_keyword(Keyword::Fn).is_some() {
            self.expect_punct(Punct::LParen, "expected `(` in function type")?;
            let mut parameters = Vec::new();
            let mut inout_parameters = Vec::new();
            self.skip_all_trivia();
            if !self.at_punct(Punct::RParen) {
                loop {
                    inout_parameters.push(self.eat_keyword(Keyword::Inout).is_some());
                    parameters.push(self.parse_type()?);
                    self.skip_all_trivia();
                    if self.eat_punct(Punct::Comma).is_none() {
                        break;
                    }
                    self.skip_all_trivia();
                    if self.at_punct(Punct::RParen) {
                        break;
                    }
                }
            }
            self.expect_punct(Punct::RParen, "expected `)` in function type")?;
            self.expect_punct(Punct::Arrow, "expected `->` in function type")?;
            let result = Box::new(self.parse_type()?);
            let uses = self.parse_uses_clause();
            TypeKind::Function {
                parameters,
                inout_parameters,
                result,
                uses,
            }
        } else if self.eat_keyword(Keyword::Dyn).is_some() {
            let (mut name, _) = self.expect_identifier("expected a trait name after `dyn`")?;
            while self.eat_punct(Punct::Dot).is_some() {
                let (segment, _) =
                    self.expect_identifier("expected a qualified trait name segment")?;
                name.push('.');
                name.push_str(&segment);
            }
            TypeKind::DynamicTrait { name }
        } else if self.eat_punct(Punct::LParen).is_some() {
            let mut items = Vec::new();
            self.skip_all_trivia();
            if !self.at_punct(Punct::RParen) {
                loop {
                    items.push(self.parse_type()?);
                    self.skip_all_trivia();
                    if self.eat_punct(Punct::Comma).is_none() {
                        break;
                    }
                    self.skip_all_trivia();
                    if self.at_punct(Punct::RParen) {
                        break;
                    }
                }
            }
            self.expect_punct(Punct::RParen, "expected `)` after tuple type")?;
            TypeKind::Tuple(items)
        } else {
            let (mut name, _) = self.expect_identifier("expected a type name")?;
            while self.eat_punct(Punct::Dot).is_some() {
                let (segment, _) =
                    self.expect_identifier("expected a qualified type name segment")?;
                name.push('.');
                name.push_str(&segment);
            }
            let mut arguments = Vec::new();
            if self.eat_punct(Punct::Lt).is_some() {
                loop {
                    arguments.push(self.parse_type()?);
                    self.skip_all_trivia();
                    if self.eat_punct(Punct::Comma).is_none() {
                        break;
                    }
                    self.skip_all_trivia();
                    if self.at_punct(Punct::Gt) {
                        break;
                    }
                }
                self.expect_punct(Punct::Gt, "expected `>` after type arguments")?;
            }
            TypeKind::Named { name, arguments }
        };

        let optional = if self.eat_punct(Punct::Pipe).is_some() {
            self.expect_keyword(
                Keyword::None,
                "expected `none` after `|` in an optional type",
            )?;
            true
        } else {
            false
        };
        let fallible = self.eat_punct(Punct::Bang).is_some();
        let end = self.previous_span().end.max(start);
        Some(TypeSyntax {
            kind,
            optional,
            fallible,
            span: Span::new(start, end),
        })
    }

    fn parse_block(&mut self) -> Option<Block> {
        let start = self
            .expect_punct(Punct::LBrace, "expected a block")?
            .span
            .start;
        let mut statements = Vec::new();
        let mut tail = None;
        loop {
            self.skip_all_trivia();
            if self.at_punct(Punct::RBrace) || self.at_eof() {
                break;
            }
            let before = self.cursor;
            let Some(parsed_statement) = self.parse_statement() else {
                self.recover_block();
                if self.cursor == before && !self.at_eof() && !self.at_punct(Punct::RBrace) {
                    self.bump();
                }
                continue;
            };
            match parsed_statement {
                ParsedStatement::Statement(statement) => statements.push(statement),
                ParsedStatement::Tail(expression) => {
                    tail = Some(Box::new(expression));
                    self.skip_all_trivia();
                    if !self.at_punct(Punct::RBrace) {
                        self.error_here("E0103", "expected `}` after block result");
                        self.recover_block();
                    }
                    break;
                }
            }
            if self.cursor == before {
                self.bump();
            }
        }
        let end = self
            .expect_punct(Punct::RBrace, "expected `}` to close block")
            .map_or(self.previous_span().end, |token| token.span.end);
        Some(Block {
            statements,
            tail,
            span: Span::new(start, end),
        })
    }

    fn parse_statement(&mut self) -> Option<ParsedStatement> {
        self.skip_inline_trivia();
        let start = self.current_span().start;
        if self.eat_keyword(Keyword::Let).is_some() {
            return self
                .parse_binding(false, start)
                .map(ParsedStatement::Statement);
        }
        if self.eat_keyword(Keyword::Var).is_some() {
            return self
                .parse_binding(true, start)
                .map(ParsedStatement::Statement);
        }
        if self.eat_keyword(Keyword::Return).is_some() {
            let value = if self.at_statement_end() {
                None
            } else {
                Some(self.parse_expression(0)?)
            };
            let end = value
                .as_ref()
                .map_or(self.previous_span().end, Expr::span_end);
            return Some(ParsedStatement::Statement(Statement::Return {
                value,
                span: Span::new(start, end),
            }));
        }
        if self.eat_keyword(Keyword::Fail).is_some() {
            let value = self.parse_expression(0)?;
            return Some(ParsedStatement::Statement(Statement::Fail {
                span: Span::new(start, value.span().end),
                value,
            }));
        }
        if self.eat_keyword(Keyword::Break).is_some() {
            return Some(ParsedStatement::Statement(Statement::Break {
                span: Span::new(start, self.previous_span().end),
            }));
        }
        if self.eat_keyword(Keyword::Continue).is_some() {
            return Some(ParsedStatement::Statement(Statement::Continue {
                span: Span::new(start, self.previous_span().end),
            }));
        }
        if self.eat_keyword(Keyword::Assert).is_some() {
            let condition = self.parse_expression(0)?;
            return Some(ParsedStatement::Statement(Statement::Assert {
                span: Span::new(start, condition.span().end),
                condition,
            }));
        }
        if self.eat_keyword(Keyword::Defer).is_some() {
            let value = self.parse_expression(0)?;
            return Some(ParsedStatement::Statement(Statement::Defer {
                span: Span::new(start, value.span().end),
                value,
            }));
        }
        if self.eat_keyword(Keyword::For).is_some() {
            let (binding, _) = self.expect_identifier("expected a loop variable")?;
            self.expect_keyword(Keyword::In, "expected `in` after loop variable")?;
            let iterable = self.parse_expression(0)?;
            let body = self.parse_block()?;
            return Some(ParsedStatement::Statement(Statement::For {
                binding,
                span: Span::new(start, body.span.end),
                iterable,
                body,
            }));
        }
        if self.eat_keyword(Keyword::While).is_some() {
            let condition = self.parse_expression(0)?;
            let body = self.parse_block()?;
            return Some(ParsedStatement::Statement(Statement::While {
                condition,
                span: Span::new(start, body.span.end),
                body,
            }));
        }
        if self.eat_keyword(Keyword::Scope).is_some() {
            let (name, _) =
                self.expect_identifier("expected a scope name after the scope keyword")?;
            let body = self.parse_block()?;
            return Some(ParsedStatement::Statement(Statement::Scope {
                name,
                span: Span::new(start, body.span.end),
                body,
            }));
        }

        let target = self.parse_expression(0)?;
        self.skip_inline_trivia();
        if let Some(operator) = self.assignment_operator() {
            let _ = self.bump();
            self.skip_all_trivia();
            let value = self.parse_expression(0)?;
            return Some(ParsedStatement::Statement(Statement::Assignment {
                span: Span::new(start, value.span().end),
                target,
                operator,
                value,
            }));
        }

        if self.only_trivia_remains_before(Punct::RBrace) {
            return Some(ParsedStatement::Tail(target));
        }
        Some(ParsedStatement::Statement(Statement::Expression {
            span: target.span(),
            value: target,
        }))
    }

    fn parse_binding(&mut self, mutable: bool, start: usize) -> Option<Statement> {
        let (name, _) = self.expect_identifier("expected a binding name")?;
        let annotation = if self.eat_punct(Punct::Colon).is_some() {
            Some(self.parse_type()?)
        } else {
            None
        };
        self.expect_punct(Punct::Eq, "expected `=` in binding declaration")?;
        self.skip_all_trivia();
        let value = self.parse_expression(0)?;
        Some(Statement::Let {
            mutable,
            name,
            annotation,
            span: Span::new(start, value.span().end),
            value,
        })
    }

    fn parse_expression(&mut self, min_precedence: u8) -> Option<Expr> {
        self.skip_inline_trivia();
        let mut left = self.parse_prefix()?;
        left = self.parse_postfix(left)?;

        loop {
            self.skip_expression_continuation_trivia();
            if let Some(operator) = self.current_binary_operator() {
                let (precedence, ast_operator) = operator;
                if precedence < min_precedence {
                    break;
                }
                let operator_span = self.bump()?.span;
                let _ = operator_span;
                self.skip_all_trivia();
                let right = self.parse_expression(precedence + 1)?;
                if matches!(
                    ast_operator,
                    BinaryOperator::Less
                        | BinaryOperator::LessEqual
                        | BinaryOperator::Greater
                        | BinaryOperator::GreaterEqual
                        | BinaryOperator::Equal
                        | BinaryOperator::NotEqual
                ) && self
                    .current_binary_operator()
                    .is_some_and(|(next_precedence, _)| next_precedence == precedence)
                {
                    self.error_here(
                        "E0110",
                        "comparison and equality operators cannot be chained",
                    );
                }
                let start = left.span().start;
                let end = right.span().end;
                left = Expr::Binary {
                    left: Box::new(left),
                    operator: ast_operator,
                    right: Box::new(right),
                    span: Span::new(start, end),
                };
            } else {
                break;
            }
        }
        if min_precedence == 0 {
            loop {
                self.skip_expression_continuation_trivia();
                let Some(catch_token) = self.eat_keyword(Keyword::Catch) else {
                    break;
                };
                let (binding, _) =
                    self.expect_identifier("expected an error binding after `catch`")?;
                let handler = self.parse_block()?;
                let start = left.span().start;
                left = Expr::Catch {
                    value: Box::new(left),
                    binding,
                    span: Span::new(start, handler.span.end),
                    handler,
                };
                let _ = catch_token;
            }
        }
        Some(left)
    }

    fn parse_prefix(&mut self) -> Option<Expr> {
        self.skip_inline_trivia();
        let start = self.current_span().start;
        if self.eat_punct(Punct::Minus).is_some() {
            self.skip_all_trivia();
            let value = self.parse_expression(PREC_UNARY)?;
            return Some(Expr::Unary {
                span: Span::new(start, value.span().end),
                operator: Punct::Minus,
                value: Box::new(value),
            });
        }
        if self.eat_punct(Punct::Ampersand).is_some() {
            self.skip_all_trivia();
            let value = self.parse_expression(PREC_UNARY)?;
            return Some(Expr::Unary {
                span: Span::new(start, value.span().end),
                operator: Punct::Ampersand,
                value: Box::new(value),
            });
        }
        if self.eat_keyword(Keyword::Not).is_some() {
            self.skip_all_trivia();
            let value = self.parse_expression(PREC_UNARY)?;
            return Some(Expr::Not {
                span: Span::new(start, value.span().end),
                value: Box::new(value),
            });
        }
        if self.at_keyword(Keyword::If) {
            return self.parse_if_expression();
        }
        if self.at_keyword(Keyword::Match) {
            return self.parse_match_expression();
        }
        if self.at_keyword(Keyword::Parallel) {
            return self.parse_parallel_expression();
        }
        if self.at_keyword(Keyword::Unsafe) {
            let start = self
                .expect_keyword(
                    Keyword::Unsafe,
                    "expected `unsafe` to start an unsafe block expression",
                )?
                .span
                .start;
            let body = self.parse_block()?;
            let span = Span::new(start, body.span.end);
            return Some(Expr::Unsafe { body, span });
        }
        if self.at_keyword(Keyword::Comptime) {
            let start = self
                .expect_keyword(
                    Keyword::Comptime,
                    "expected `comptime` to start a compile-time block expression",
                )?
                .span
                .start;
            let body = self.parse_block()?;
            let span = Span::new(start, body.span.end);
            return Some(Expr::Comptime { body, span });
        }
        if self.at_punct(Punct::LBrace) {
            return self.parse_block().map(Expr::Block);
        }
        if matches!(
            self.kind(),
            Some(TokenKind::Eof)
                | Some(TokenKind::Punct(
                    Punct::RBrace | Punct::RParen | Punct::RBracket | Punct::Comma | Punct::Colon
                ))
        ) {
            self.error_here("E0103", "expected an expression");
            return None;
        }
        let token = self.bump()?;
        let span = token.span;
        match token.kind {
            TokenKind::Identifier(value) => {
                let name = Expr::Name {
                    value: value.clone(),
                    span,
                };
                if !self.suppress_lambda && self.eat_punct(Punct::FatArrow).is_some() {
                    self.skip_all_trivia();
                    let body = self.parse_expression(0)?;
                    return Some(Expr::Lambda {
                        parameters: vec![LambdaParameter {
                            name: value,
                            inout: false,
                            ty: None,
                            span,
                        }],
                        span: Span::new(span.start, body.span().end),
                        body: Box::new(body),
                    });
                }
                Some(name)
            }
            TokenKind::IntegerLiteral(value) => Some(Expr::Integer { value, span }),
            TokenKind::FloatLiteral(value) => Some(Expr::Float { value, span }),
            TokenKind::StringLiteral { kind, lexeme } => {
                if kind == StringKind::Quoted {
                    match parse_interpolated_parts(&lexeme, span) {
                        Ok(Some(parts)) => Some(Expr::InterpolatedString { parts, span }),
                        Ok(None) => Some(Expr::String {
                            kind,
                            value: lexeme,
                            span,
                        }),
                        Err(diagnostic) => {
                            self.diagnostics.push(diagnostic);
                            None
                        }
                    }
                } else {
                    Some(Expr::String {
                        kind,
                        value: lexeme,
                        span,
                    })
                }
            }
            TokenKind::Keyword(Keyword::True) => Some(Expr::Boolean { value: true, span }),
            TokenKind::Keyword(Keyword::False) => Some(Expr::Boolean { value: false, span }),
            TokenKind::Keyword(Keyword::None) => Some(Expr::None { span }),
            TokenKind::Punct(Punct::LParen) => self.parse_parenthesized(span.start),
            TokenKind::Punct(Punct::LBracket) => self.parse_bracket_literal(span.start),
            _ => {
                self.diagnostics.push(
                    Diagnostic::error("E0103", "expected an expression", span).with_help(
                        "write a literal, name, collection, call, or parenthesized expression",
                    ),
                );
                None
            }
        }
    }

    fn parse_postfix(&mut self, mut expression: Expr) -> Option<Expr> {
        loop {
            self.skip_expression_continuation_trivia();
            if self.eat_punct(Punct::LParen).is_some() {
                let start = expression.span().start;
                let mut arguments = Vec::new();
                self.skip_all_trivia();
                if !self.at_punct(Punct::RParen) {
                    loop {
                        let arg_start = self.current_span().start;
                        let inout = self.eat_keyword(Keyword::Inout).is_some();
                        let name = if self.named_argument_ahead() {
                            let (arg_name, _) = self.expect_identifier("expected argument name")?;
                            self.expect_punct(Punct::Colon, "expected `:` after argument name")?;
                            Some(arg_name)
                        } else {
                            None
                        };
                        let value = self.parse_expression(0)?;
                        arguments.push(Argument {
                            name,
                            inout,
                            span: Span::new(arg_start, value.span().end),
                            value,
                        });
                        self.skip_all_trivia();
                        if self.eat_punct(Punct::Comma).is_none() {
                            break;
                        }
                        self.skip_all_trivia();
                        if self.at_punct(Punct::RParen) {
                            break;
                        }
                    }
                }
                let end = self
                    .expect_punct(Punct::RParen, "expected `)` after arguments")?
                    .span
                    .end;
                expression = Expr::Call {
                    callee: Box::new(expression),
                    arguments,
                    span: Span::new(start, end),
                };
                continue;
            }
            if self.eat_punct(Punct::LBracket).is_some() {
                let start = expression.span().start;
                self.skip_all_trivia();
                let index = self.parse_expression(0)?;
                let end = self
                    .expect_punct(Punct::RBracket, "expected `]` after index")?
                    .span
                    .end;
                expression = Expr::Index {
                    base: Box::new(expression),
                    index: Box::new(index),
                    span: Span::new(start, end),
                };
                continue;
            }
            if self.eat_punct(Punct::Dot).is_some() {
                let start = expression.span().start;
                let (name, name_span) =
                    self.expect_identifier("expected a member name after `.`")?;
                expression = Expr::Member {
                    base: Box::new(expression),
                    name,
                    span: Span::new(start, name_span.end),
                };
                continue;
            }
            if let Some(token) = self.eat_punct(Punct::Question) {
                let start = expression.span().start;
                expression = Expr::Propagate {
                    value: Box::new(expression),
                    span: Span::new(start, token.span.end),
                };
                continue;
            }
            break;
        }
        Some(expression)
    }

    fn parse_parenthesized(&mut self, start: usize) -> Option<Expr> {
        let lambda_checkpoint = self.cursor;
        let diagnostic_checkpoint = self.diagnostics.len();
        if let Some(parameters) = self.try_parse_parenthesized_lambda_parameters() {
            if self.eat_punct(Punct::FatArrow).is_some() {
                self.skip_all_trivia();
                let body = self.parse_expression(0)?;
                return Some(Expr::Lambda {
                    parameters,
                    span: Span::new(start, body.span().end),
                    body: Box::new(body),
                });
            }
        }
        self.cursor = lambda_checkpoint;
        self.diagnostics.truncate(diagnostic_checkpoint);
        self.skip_all_trivia();
        if self.at_punct(Punct::RParen) {
            let end = self.bump()?.span.end;
            return Some(Expr::Tuple {
                items: Vec::new(),
                span: Span::new(start, end),
            });
        }
        let first = self.parse_expression(0)?;
        self.skip_all_trivia();
        if self.eat_punct(Punct::Comma).is_some() {
            let mut items = vec![first];
            loop {
                self.skip_all_trivia();
                if self.at_punct(Punct::RParen) {
                    break;
                }
                items.push(self.parse_expression(0)?);
                self.skip_all_trivia();
                if self.eat_punct(Punct::Comma).is_none() {
                    break;
                }
            }
            let end = self
                .expect_punct(Punct::RParen, "expected `)` after tuple")?
                .span
                .end;
            Some(Expr::Tuple {
                items,
                span: Span::new(start, end),
            })
        } else {
            let end = self
                .expect_punct(Punct::RParen, "expected `)` after expression")?
                .span
                .end;
            Some(Expr::Group {
                value: Box::new(first),
                span: Span::new(start, end),
            })
        }
    }

    fn try_parse_parenthesized_lambda_parameters(&mut self) -> Option<Vec<LambdaParameter>> {
        let checkpoint = self.cursor;
        let diagnostic_checkpoint = self.diagnostics.len();
        let mut parameters = Vec::new();
        self.skip_all_trivia();
        if !self.at_punct(Punct::RParen) {
            loop {
                let inout = self.eat_keyword(Keyword::Inout).is_some();
                self.skip_all_trivia();
                let Some(TokenKind::Identifier(name)) = self.kind().cloned() else {
                    self.cursor = checkpoint;
                    self.diagnostics.truncate(diagnostic_checkpoint);
                    return None;
                };
                let name_token = self.bump()?;
                self.skip_all_trivia();
                let ty = if self.eat_punct(Punct::Colon).is_some() {
                    self.skip_all_trivia();
                    match self.parse_type() {
                        Some(ty) => Some(ty),
                        None => {
                            self.cursor = checkpoint;
                            self.diagnostics.truncate(diagnostic_checkpoint);
                            return None;
                        }
                    }
                } else {
                    None
                };
                let end = ty
                    .as_ref()
                    .map_or(name_token.span.end, |value| value.span.end);
                parameters.push(LambdaParameter {
                    name,
                    inout,
                    ty,
                    span: Span::new(name_token.span.start, end),
                });
                self.skip_all_trivia();
                if self.eat_punct(Punct::Comma).is_none() {
                    break;
                }
                self.skip_all_trivia();
                if self.at_punct(Punct::RParen) {
                    break;
                }
            }
        }
        if self.eat_punct(Punct::RParen).is_none() {
            self.cursor = checkpoint;
            self.diagnostics.truncate(diagnostic_checkpoint);
            return None;
        }
        Some(parameters)
    }

    fn parse_bracket_literal(&mut self, start: usize) -> Option<Expr> {
        self.skip_all_trivia();
        if self.eat_punct(Punct::Colon).is_some() {
            let end = self
                .expect_punct(Punct::RBracket, "expected `]` after empty map")?
                .span
                .end;
            return Some(Expr::Map {
                entries: Vec::new(),
                span: Span::new(start, end),
            });
        }
        if self.at_punct(Punct::RBracket) {
            let end = self.bump()?.span.end;
            return Some(Expr::List {
                items: Vec::new(),
                span: Span::new(start, end),
            });
        }
        let first = self.parse_expression(0)?;
        self.skip_all_trivia();
        if self.eat_punct(Punct::Colon).is_some() {
            let value = self.parse_expression(0)?;
            let mut entries = vec![(first, value)];
            loop {
                self.skip_all_trivia();
                if self.eat_punct(Punct::Comma).is_none() {
                    break;
                }
                self.skip_all_trivia();
                if self.at_punct(Punct::RBracket) {
                    break;
                }
                let key = self.parse_expression(0)?;
                self.expect_punct(Punct::Colon, "expected `:` between map key and value")?;
                let value = self.parse_expression(0)?;
                entries.push((key, value));
            }
            let end = self
                .expect_punct(Punct::RBracket, "expected `]` after map")?
                .span
                .end;
            Some(Expr::Map {
                entries,
                span: Span::new(start, end),
            })
        } else {
            let mut items = vec![first];
            loop {
                self.skip_all_trivia();
                if self.eat_punct(Punct::Comma).is_none() {
                    break;
                }
                self.skip_all_trivia();
                if self.at_punct(Punct::RBracket) {
                    break;
                }
                items.push(self.parse_expression(0)?);
            }
            let end = self
                .expect_punct(Punct::RBracket, "expected `]` after list")?
                .span
                .end;
            Some(Expr::List {
                items,
                span: Span::new(start, end),
            })
        }
    }

    fn parse_match_expression(&mut self) -> Option<Expr> {
        let start = self
            .expect_keyword(
                Keyword::Match,
                "expected `match` to start a match expression",
            )?
            .span
            .start;
        let subject = self.parse_expression(0)?;
        self.expect_punct(Punct::LBrace, "expected `{` after match subject")?;
        let mut arms = Vec::new();

        loop {
            self.skip_all_trivia();
            if self.at_punct(Punct::RBrace) || self.at_eof() {
                break;
            }

            let arm_start = self.current_span().start;
            let pattern = self.parse_pattern()?;
            self.skip_all_trivia();
            let guard = if self.eat_keyword(Keyword::If).is_some() {
                self.skip_all_trivia();
                let previous = self.suppress_lambda;
                self.suppress_lambda = true;
                let parsed_guard = self.parse_expression(0);
                self.suppress_lambda = previous;
                Some(parsed_guard?)
            } else {
                None
            };
            self.expect_punct(Punct::FatArrow, "expected `=>` after match pattern")?;
            self.skip_all_trivia();
            let value = self.parse_expression(0)?;
            arms.push(MatchArm {
                span: Span::new(arm_start, value.span().end),
                pattern,
                guard,
                value,
            });

            self.skip_all_trivia();
            let _ = self.eat_punct(Punct::Comma);
        }

        let end = self
            .expect_punct(Punct::RBrace, "expected `}` after match arms")?
            .span
            .end;
        Some(Expr::Match {
            subject: Box::new(subject),
            arms,
            span: Span::new(start, end),
        })
    }

    fn parse_parallel_expression(&mut self) -> Option<Expr> {
        let start = self
            .expect_keyword(
                Keyword::Parallel,
                "expected `parallel` to start a parallel expression",
            )?
            .span
            .start;
        let limit = if self.eat_punct(Punct::LParen).is_some() {
            self.skip_all_trivia();
            let (name, name_span) =
                self.expect_identifier("expected `limit` in parallel options")?;
            if name != "limit" {
                self.diagnostics.push(
                    Diagnostic::error(
                        "E0112",
                        "the only supported parallel option is `limit`",
                        name_span,
                    )
                    .with_help("write `parallel(limit: 8) { ... }` or omit the option"),
                );
                return None;
            }
            self.expect_punct(Punct::Colon, "expected `:` after parallel option name")?;
            self.skip_all_trivia();
            let value = self.parse_expression(0)?;
            self.expect_punct(Punct::RParen, "expected `)` after parallel limit")?;
            Some(Box::new(value))
        } else {
            None
        };

        if self.at_keyword(Keyword::For) {
            self.bump()?;
            let (binding, _) =
                self.expect_identifier("expected a loop binding after `parallel for`")?;
            self.expect_keyword(Keyword::In, "expected `in` after parallel loop binding")?;
            let iterable = Box::new(self.parse_expression(0)?);
            let body = self.parse_block()?;
            let span = Span::new(start, body.span.end);
            return Some(Expr::ParallelFor {
                limit,
                binding,
                iterable,
                body,
                span,
            });
        }
        self.expect_punct(
            Punct::LBrace,
            "expected `{` or `for` after `parallel` options",
        )?;
        let mut tasks = Vec::new();
        loop {
            self.skip_all_trivia();
            if self.at_punct(Punct::RBrace) || self.at_eof() {
                break;
            }
            tasks.push(self.parse_expression(0)?);
            self.skip_all_trivia();
            let _ = self.eat_punct(Punct::Comma);
        }
        let end = self
            .expect_punct(Punct::RBrace, "expected `}` after parallel tasks")?
            .span
            .end;
        if tasks.is_empty() {
            self.diagnostics.push(
                Diagnostic::error(
                    "E0113",
                    "a parallel expression must contain at least one task",
                    Span::new(start, end),
                )
                .with_help("add one or more comma-separated task expressions"),
            );
        }
        Some(Expr::Parallel {
            limit,
            tasks,
            span: Span::new(start, end),
        })
    }

    fn parse_pattern(&mut self) -> Option<Pattern> {
        self.skip_all_trivia();
        let token = self.bump()?;
        let span = token.span;
        match token.kind {
            TokenKind::Identifier(name) if name == "_" => Some(Pattern::Wildcard { span }),
            TokenKind::Identifier(name) => {
                if self.eat_punct(Punct::LParen).is_some() {
                    let mut arguments = Vec::new();
                    self.skip_all_trivia();
                    if !self.at_punct(Punct::RParen) {
                        loop {
                            arguments.push(self.parse_pattern()?);
                            self.skip_all_trivia();
                            if self.eat_punct(Punct::Comma).is_none() {
                                break;
                            }
                            self.skip_all_trivia();
                            if self.at_punct(Punct::RParen) {
                                break;
                            }
                        }
                    }
                    let end = self
                        .expect_punct(Punct::RParen, "expected `)` after variant pattern")?
                        .span
                        .end;
                    Some(Pattern::Variant {
                        name,
                        arguments,
                        span: Span::new(span.start, end),
                    })
                } else if name.chars().next().is_some_and(char::is_uppercase) {
                    Some(Pattern::Variant {
                        name,
                        arguments: Vec::new(),
                        span,
                    })
                } else {
                    Some(Pattern::Binding { name, span })
                }
            }
            TokenKind::IntegerLiteral(value) => Some(Pattern::Integer { value, span }),
            TokenKind::FloatLiteral(value) => Some(Pattern::Float { value, span }),
            TokenKind::Punct(Punct::Minus) => {
                let next = self.bump()?;
                let signed_span = Span::new(span.start, next.span.end);
                match next.kind {
                    TokenKind::IntegerLiteral(value) => Some(Pattern::Integer {
                        value: format!("-{value}"),
                        span: signed_span,
                    }),
                    TokenKind::FloatLiteral(value) => Some(Pattern::Float {
                        value: format!("-{value}"),
                        span: signed_span,
                    }),
                    _ => {
                        self.diagnostics.push(
                            Diagnostic::error(
                                "E0111",
                                "expected a number after `-` in pattern",
                                next.span,
                            )
                            .with_help("negative match patterns must be numeric literals"),
                        );
                        None
                    }
                }
            }
            TokenKind::StringLiteral { kind, lexeme } => Some(Pattern::String {
                kind,
                value: lexeme,
                span,
            }),
            TokenKind::Keyword(Keyword::True) => Some(Pattern::Boolean { value: true, span }),
            TokenKind::Keyword(Keyword::False) => Some(Pattern::Boolean { value: false, span }),
            TokenKind::Keyword(Keyword::None) => Some(Pattern::None { span }),
            TokenKind::Punct(Punct::LParen) => {
                self.skip_all_trivia();
                let first = self.parse_pattern()?;
                self.skip_all_trivia();
                if self.eat_punct(Punct::Comma).is_none() {
                    let _ = self.expect_punct(Punct::RParen, "expected `)` after pattern")?;
                    Some(first)
                } else {
                    let mut items = vec![first];
                    loop {
                        self.skip_all_trivia();
                        if self.at_punct(Punct::RParen) {
                            break;
                        }
                        items.push(self.parse_pattern()?);
                        self.skip_all_trivia();
                        if self.eat_punct(Punct::Comma).is_none() {
                            break;
                        }
                    }
                    let end = self
                        .expect_punct(Punct::RParen, "expected `)` after tuple pattern")?
                        .span
                        .end;
                    Some(Pattern::Tuple {
                        items,
                        span: Span::new(span.start, end),
                    })
                }
            }
            _ => {
                self.diagnostics.push(
                    Diagnostic::error("E0111", "expected a match pattern", span).with_help(
                        "use `_`, a binding, a literal, a tuple, or an enum variant pattern",
                    ),
                );
                None
            }
        }
    }

    fn parse_if_expression(&mut self) -> Option<Expr> {
        let start = self
            .expect_keyword(
                Keyword::If,
                "expected `if` to start a conditional expression",
            )?
            .span
            .start;
        let condition = self.parse_expression(0)?;
        let then_block = self.parse_block()?;
        self.skip_all_trivia();
        let else_branch = if self.eat_keyword(Keyword::Else).is_some() {
            self.skip_all_trivia();
            if self.at_keyword(Keyword::If) {
                Some(Box::new(self.parse_if_expression()?))
            } else {
                Some(Box::new(Expr::Block(self.parse_block()?)))
            }
        } else {
            None
        };
        let end = else_branch
            .as_ref()
            .map_or(then_block.span.end, |branch| branch.span().end);
        Some(Expr::If {
            condition: Box::new(condition),
            then_block,
            else_branch,
            span: Span::new(start, end),
        })
    }

    fn current_binary_operator(&mut self) -> Option<(u8, BinaryOperator)> {
        self.skip_inline_trivia();
        match self.kind()? {
            TokenKind::Punct(Punct::PipeForward) => Some((PREC_PIPE, BinaryOperator::PipeForward)),
            TokenKind::Keyword(Keyword::Or) => Some((PREC_OR, BinaryOperator::Or)),
            TokenKind::Keyword(Keyword::And) => Some((PREC_AND, BinaryOperator::And)),
            TokenKind::Punct(Punct::EqEq) => Some((PREC_EQUALITY, BinaryOperator::Equal)),
            TokenKind::Punct(Punct::BangEq) => Some((PREC_EQUALITY, BinaryOperator::NotEqual)),
            TokenKind::Punct(Punct::Lt) => Some((PREC_COMPARISON, BinaryOperator::Less)),
            TokenKind::Punct(Punct::LtEq) => Some((PREC_COMPARISON, BinaryOperator::LessEqual)),
            TokenKind::Punct(Punct::Gt) => Some((PREC_COMPARISON, BinaryOperator::Greater)),
            TokenKind::Punct(Punct::GtEq) => Some((PREC_COMPARISON, BinaryOperator::GreaterEqual)),
            TokenKind::Punct(Punct::DotDot) => Some((PREC_RANGE, BinaryOperator::Range)),
            TokenKind::Punct(Punct::DotDotEq) => Some((PREC_RANGE, BinaryOperator::InclusiveRange)),
            TokenKind::Punct(Punct::Plus) => Some((PREC_ADDITIVE, BinaryOperator::Add)),
            TokenKind::Punct(Punct::Minus) => Some((PREC_ADDITIVE, BinaryOperator::Subtract)),
            TokenKind::Punct(Punct::Star) => Some((PREC_MULTIPLICATIVE, BinaryOperator::Multiply)),
            TokenKind::Punct(Punct::Slash) => Some((PREC_MULTIPLICATIVE, BinaryOperator::Divide)),
            TokenKind::Punct(Punct::SlashSlash) => {
                Some((PREC_MULTIPLICATIVE, BinaryOperator::IntegerDivide))
            }
            TokenKind::Punct(Punct::Percent) => {
                Some((PREC_MULTIPLICATIVE, BinaryOperator::Remainder))
            }
            _ => None,
        }
    }

    fn assignment_operator(&mut self) -> Option<Punct> {
        match self.kind()? {
            TokenKind::Punct(
                operator @ (Punct::Eq
                | Punct::PlusEq
                | Punct::MinusEq
                | Punct::StarEq
                | Punct::SlashEq
                | Punct::SlashSlashEq
                | Punct::PercentEq),
            ) => Some(*operator),
            _ => None,
        }
    }

    fn named_argument_ahead(&mut self) -> bool {
        self.skip_inline_trivia();
        matches!(self.kind(), Some(TokenKind::Identifier(_)))
            && self
                .peek_after_inline_trivia(1)
                .is_some_and(|kind| *kind == TokenKind::Punct(Punct::Colon))
    }

    fn at_statement_end(&mut self) -> bool {
        self.skip_inline_trivia();
        matches!(
            self.kind(),
            None | Some(TokenKind::Eof)
                | Some(TokenKind::Trivia(TriviaKind::Newline))
                | Some(TokenKind::Punct(Punct::RBrace))
        )
    }

    fn only_trivia_remains_before(&self, punctuation: Punct) -> bool {
        let mut index = self.cursor;
        while let Some(token) = self.tokens.get(index) {
            match &token.kind {
                TokenKind::Trivia(_) => index += 1,
                TokenKind::Punct(found) => return *found == punctuation,
                TokenKind::Eof => return false,
                _ => return false,
            }
        }
        false
    }

    fn skip_expression_continuation_trivia(&mut self) {
        let mut lookahead = self.cursor;
        let mut saw_newline = false;
        while let Some(token) = self.tokens.get(lookahead) {
            match &token.kind {
                TokenKind::Trivia(TriviaKind::Newline) => {
                    saw_newline = true;
                    lookahead += 1;
                }
                TokenKind::Trivia(_) => lookahead += 1,
                _ => break,
            }
        }
        if saw_newline
            && self.tokens.get(lookahead).is_some_and(|token| {
                matches!(
                    &token.kind,
                    TokenKind::Punct(Punct::PipeForward | Punct::Dot)
                )
            })
        {
            self.cursor = lookahead;
        } else {
            self.skip_inline_trivia();
        }
    }

    fn recover_module_item(&mut self) {
        while !self.at_eof() {
            if self.at_punct(Punct::RBrace) {
                return;
            }
            if matches!(self.kind(), Some(TokenKind::Trivia(TriviaKind::Newline))) {
                self.skip_all_trivia();
                return;
            }
            if matches!(
                self.kind(),
                Some(TokenKind::Keyword(
                    Keyword::Fn | Keyword::Const | Keyword::Test | Keyword::Pub
                ))
            ) {
                return;
            }
            self.bump();
        }
    }

    fn recover_block(&mut self) {
        while !self.at_eof() && !self.at_punct(Punct::RBrace) {
            if matches!(self.kind(), Some(TokenKind::Trivia(TriviaKind::Newline))) {
                self.skip_all_trivia();
                return;
            }
            self.bump();
        }
    }

    fn error_here(&mut self, code: &str, message: &str) {
        let span = self.current_span();
        self.diagnostics
            .push(Diagnostic::error(code, message, span));
    }

    fn error_previous(&mut self, code: &str, message: &str) {
        let span = self.previous_span();
        self.diagnostics
            .push(Diagnostic::error(code, message, span));
    }

    fn expect_identifier(&mut self, message: &str) -> Option<(String, Span)> {
        match self.bump_kind()? {
            TokenKind::Identifier(value) => Some((value, self.previous_span())),
            _ => {
                self.error_previous("E0102", message);
                None
            }
        }
    }

    fn expect_keyword(&mut self, keyword: Keyword, message: &str) -> Option<Token> {
        if self.at_keyword(keyword) {
            self.bump()
        } else {
            self.error_here("E0102", message);
            None
        }
    }

    fn expect_punct(&mut self, punctuation: Punct, message: &str) -> Option<Token> {
        if self.at_punct(punctuation) {
            self.bump()
        } else {
            self.error_here("E0102", message);
            None
        }
    }

    fn eat_keyword(&mut self, keyword: Keyword) -> Option<Token> {
        if self.at_keyword(keyword) {
            self.bump()
        } else {
            None
        }
    }

    fn eat_punct(&mut self, punctuation: Punct) -> Option<Token> {
        if self.at_punct(punctuation) {
            self.bump()
        } else {
            None
        }
    }

    fn at_keyword(&mut self, keyword: Keyword) -> bool {
        matches!(self.kind(), Some(TokenKind::Keyword(found)) if *found == keyword)
    }

    fn at_punct(&mut self, punctuation: Punct) -> bool {
        matches!(self.kind(), Some(TokenKind::Punct(found)) if *found == punctuation)
    }

    fn at_eof(&mut self) -> bool {
        matches!(self.kind(), None | Some(TokenKind::Eof))
    }

    fn kind(&mut self) -> Option<&TokenKind> {
        self.skip_inline_trivia();
        self.tokens.get(self.cursor).map(|token| &token.kind)
    }

    fn bump_kind(&mut self) -> Option<TokenKind> {
        self.bump().map(|token| token.kind)
    }

    fn bump(&mut self) -> Option<Token> {
        self.skip_inline_trivia();
        let token = self.tokens.get(self.cursor)?.clone();
        if !matches!(token.kind, TokenKind::Eof) {
            self.cursor += 1;
        }
        Some(token)
    }

    fn current_span(&self) -> Span {
        self.tokens
            .get(self.cursor)
            .map_or(Span::empty(self.source.len()), |token| token.span)
    }

    fn previous_span(&self) -> Span {
        self.cursor
            .checked_sub(1)
            .and_then(|index| self.tokens.get(index))
            .map_or(Span::empty(0), |token| token.span)
    }

    fn peek_after_inline_trivia(&self, significant_count: usize) -> Option<&TokenKind> {
        let mut index = self.cursor;
        let mut seen = 0;
        while let Some(token) = self.tokens.get(index) {
            if !is_inline_trivia(&token.kind) {
                if seen == significant_count {
                    return Some(&token.kind);
                }
                seen += 1;
            }
            index += 1;
        }
        None
    }

    fn skip_inline_trivia(&mut self) {
        while self
            .tokens
            .get(self.cursor)
            .is_some_and(|token| is_inline_trivia(&token.kind))
        {
            self.cursor += 1;
        }
    }

    fn skip_all_trivia(&mut self) {
        while self
            .tokens
            .get(self.cursor)
            .is_some_and(|token| matches!(&token.kind, TokenKind::Trivia(_)))
        {
            self.cursor += 1;
        }
    }
}

#[derive(Clone, Debug)]
enum ParsedStatement {
    Statement(Statement),
    Tail(Expr),
}

impl Expr {
    fn span_end(&self) -> usize {
        self.span().end
    }
}

fn is_inline_trivia(kind: &TokenKind) -> bool {
    matches!(
        kind,
        TokenKind::Trivia(
            TriviaKind::Whitespace | TriviaKind::LineComment | TriviaKind::DocumentationComment
        )
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn no_errors(source: &str) -> ParseResult {
        let result = parse(source);
        assert!(
            result.diagnostics.is_empty(),
            "unexpected diagnostics for {source:?}: {:#?}",
            result.diagnostics
        );
        result
    }

    #[test]
    fn parses_interpolated_strings_and_escaped_braces() {
        let result = parse(r#"fn main(name: Str) -> Str { "hello {name}! {{ok}}" }"#);
        assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
        let Item::Function(function) = &result.module.items[0] else {
            panic!("expected function");
        };
        let Some(Expr::InterpolatedString { parts, .. }) = function.body.tail.as_deref() else {
            panic!("expected interpolated string");
        };
        assert_eq!(parts.len(), 3);
        assert!(matches!(parts[1], crate::ast::StringPart::Expression(_)));
        assert_eq!(parts[2], crate::ast::StringPart::Text("! {ok}".into()));
    }

    #[test]
    fn parses_literal_escaped_braces_without_interpolation() {
        let result = parse(r#"fn main() -> Str { "{{literal}}" }"#);
        assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
        let Item::Function(function) = &result.module.items[0] else {
            panic!("expected function");
        };
        let Some(Expr::InterpolatedString { parts, .. }) = function.body.tail.as_deref() else {
            panic!("expected escaped-brace string");
        };
        assert_eq!(parts, &[crate::ast::StringPart::Text("{literal}".into())]);
    }

    #[test]
    fn interpolation_scanner_ignores_braces_inside_embedded_strings_and_blocks() {
        let result = parse(r#"fn main() -> Str { "value={if true { \"}}\" } else { \"{{\" }}" }"#);
        assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
        let Item::Function(function) = &result.module.items[0] else {
            panic!("expected function");
        };
        assert!(matches!(
            function.body.tail.as_deref(),
            Some(Expr::InterpolatedString { .. })
        ));
    }

    #[test]
    fn rejects_unmatched_and_empty_interpolation_braces() {
        let unmatched = parse(r#"fn main() -> Str { "bad }" }"#);
        assert!(
            unmatched
                .diagnostics
                .iter()
                .any(|diagnostic| diagnostic.code == "E0131")
        );
        let empty = parse(r#"fn main() -> Str { "bad {}" }"#);
        assert!(
            empty
                .diagnostics
                .iter()
                .any(|diagnostic| diagnostic.code == "E0132")
        );
    }

    #[test]
    fn raw_and_multiline_strings_remain_non_interpolating() {
        let result = parse(r#"fn main() { let raw = r"{name}" let multi = """{name}""" }"#);
        assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
        let debug = format!("{:?}", result.module);
        assert!(!debug.contains("InterpolatedString"));
    }

    #[test]
    fn parses_function_declarations_and_parameters() {
        let result = no_errors("fn add(a: Int, b: Int = 2) -> Int { a + b }");
        assert_eq!(result.module.items.len(), 1);
        let Item::Function(function) = &result.module.items[0] else {
            panic!("expected function")
        };
        assert_eq!(function.name, "add");
        assert_eq!(function.parameters.len(), 2);
        assert_eq!(
            function.body.tail.as_deref().map(Expr::span),
            Some(Span::new(36, 41))
        );
    }

    #[test]
    fn parses_bindings_assignments_and_returns() {
        let result = no_errors("fn main() {\n  var count = 1\n  count += 2\n  return count\n}");
        let Item::Function(function) = &result.module.items[0] else {
            panic!("expected function")
        };
        assert_eq!(function.body.statements.len(), 3);
        assert!(matches!(
            &function.body.statements[0],
            Statement::Let { mutable: true, .. }
        ));
        assert!(matches!(
            &function.body.statements[1],
            Statement::Assignment {
                operator: Punct::PlusEq,
                ..
            }
        ));
        assert!(matches!(
            &function.body.statements[2],
            Statement::Return { .. }
        ));
    }

    #[test]
    fn respects_pratt_operator_precedence() {
        let result = no_errors("fn f() { 1 + 2 * 3 }");
        let Item::Function(function) = &result.module.items[0] else {
            panic!("expected function")
        };
        let Some(Expr::Binary {
            left,
            operator,
            right,
            ..
        }) = function.body.tail.as_deref()
        else {
            panic!("expected binary")
        };
        assert_eq!(*operator, BinaryOperator::Add);
        assert!(matches!(left.as_ref(), Expr::Integer { value, .. } if value == "1"));
        assert!(matches!(
            right.as_ref(),
            Expr::Binary {
                operator: BinaryOperator::Multiply,
                ..
            }
        ));
    }

    #[test]
    fn parses_postfix_calls_members_indices_and_propagation() {
        let result = no_errors("fn f() { client.get(\"/\")?.items[0] }");
        let Item::Function(function) = &result.module.items[0] else {
            panic!("expected function")
        };
        assert!(matches!(
            function.body.tail.as_deref(),
            Some(Expr::Index { .. })
        ));
    }

    #[test]
    fn parses_lists_maps_tuples_and_empty_map() {
        let result = no_errors("fn f() { let xs = [1, 2]\nlet m = [\"a\": 1]\n[(xs, m), [:]] }");
        let Item::Function(function) = &result.module.items[0] else {
            panic!("expected function")
        };
        assert_eq!(function.body.statements.len(), 2);
        assert!(matches!(
            function.body.tail.as_deref(),
            Some(Expr::List { .. })
        ));
    }

    #[test]
    fn parses_if_else_expressions() {
        let result = no_errors("fn f() { if ready { 1 } else { 2 } }");
        let Item::Function(function) = &result.module.items[0] else {
            panic!("expected function")
        };
        assert!(matches!(
            function.body.tail.as_deref(),
            Some(Expr::If { .. })
        ));
    }

    #[test]
    fn preserves_original_trivia_tokens_for_formatting() {
        let source = "fn f() { # comment\n  1 +\n    2\n}";
        let result = no_errors(source);
        assert!(
            result
                .tokens
                .iter()
                .any(|token| token.kind == TokenKind::Trivia(TriviaKind::LineComment))
        );
        assert!(
            result
                .tokens
                .iter()
                .any(|token| token.kind == TokenKind::Trivia(TriviaKind::Newline))
        );
    }

    #[test]
    fn invalid_expression_reports_diagnostic_and_recovers() {
        let result = parse("fn f() { @\n  2\n}");
        assert!(!result.diagnostics.is_empty());
        assert_eq!(result.diagnostics[0].code, "E0001");
    }
    #[test]
    fn parses_generic_functions_and_effect_annotations() {
        let result = no_errors(
            "pub fn first<T: Display + Clone>(items: List<T>) -> T uses files.read { items[0] }",
        );
        let Item::Function(function) = &result.module.items[0] else {
            panic!("expected function")
        };
        assert!(function.is_public);
        assert_eq!(function.generics.len(), 1);
        assert_eq!(
            function.generics[0]
                .bounds
                .iter()
                .map(|bound| bound.name.as_str())
                .collect::<Vec<_>>(),
            vec!["Display", "Clone"]
        );
        assert_eq!(function.uses, vec!["files.read"]);
    }

    #[test]
    fn parses_parameterized_generic_trait_bounds() {
        let result = no_errors("fn require<T: Convert<Int> + Display>(value: T) {}");
        let Item::Function(function) = &result.module.items[0] else {
            panic!("expected function")
        };
        let bound = &function.generics[0].bounds[0];
        assert_eq!(bound.name, "Convert");
        assert_eq!(bound.arguments.len(), 1);
        assert!(
            matches!(&bound.arguments[0].kind, TypeKind::Named { name, arguments } if name == "Int" && arguments.is_empty())
        );
        assert_eq!(function.generics[0].bounds[1].name, "Display");
    }

    #[test]
    fn parses_generic_trait_method_signatures() {
        let result = no_errors("trait Convert { fn convert<T>(self: Self, value: T) -> T }");
        let Item::Trait(declaration) = &result.module.items[0] else {
            panic!("expected trait declaration");
        };
        assert_eq!(declaration.functions[0].generics.len(), 1);
        assert_eq!(declaration.functions[0].generics[0].name, "T");
    }

    #[test]
    fn parses_forward_referenced_generic_trait_bound_arguments() {
        let result = no_errors("fn convert<T: Convert<U>, U>(value: T, target: U) {}");
        let Item::Function(function) = &result.module.items[0] else {
            panic!("expected function");
        };
        assert_eq!(function.generics[0].bounds[0].name, "Convert");
        assert_eq!(function.generics[0].bounds[0].arguments.len(), 1);
        assert!(matches!(
            &function.generics[0].bounds[0].arguments[0].kind,
            TypeKind::Named { name, arguments } if name == "U" && arguments.is_empty()
        ));
    }

    #[test]
    fn parses_constant_and_test_declarations() {
        let result = no_errors("const LIMIT: Int = 10\ntest \"adds\" { assert 1 + 2 == 3 }");
        assert_eq!(result.module.items.len(), 2);
        assert!(matches!(&result.module.items[0], Item::Constant(_)));
        assert!(matches!(&result.module.items[1], Item::Test(_)));
    }

    #[test]
    fn handles_operator_continuation_at_line_start_for_pipeline() {
        let result = no_errors("fn f() { [1, 2, 3]\n  |> filter(x => x > 1) }");
        let Item::Function(function) = &result.module.items[0] else {
            panic!("expected function")
        };
        assert!(matches!(
            function.body.tail.as_deref(),
            Some(Expr::Binary {
                operator: BinaryOperator::PipeForward,
                ..
            })
        ));
    }

    #[test]
    fn reports_chained_comparisons_without_panicking() {
        let result = parse("fn f() { 1 < 2 < 3 }");
        assert!(
            result
                .diagnostics
                .iter()
                .any(|diagnostic| diagnostic.code == "E0110")
        );
    }

    #[test]
    fn continues_after_invalid_statement_in_a_block() {
        let result = parse("fn f() { @\n  let good = 1\n  good }");
        let Item::Function(function) = &result.module.items[0] else {
            panic!("expected function")
        };
        assert_eq!(function.body.statements.len(), 1);
        assert!(function.body.tail.is_some());
    }

    #[test]
    fn parses_comptime_block_expression() {
        let result = no_errors("fn squares() { comptime { [1, 2, 3] } }");
        let Item::Function(function) = &result.module.items[0] else {
            panic!("expected function")
        };
        let Some(Expr::Comptime { body, .. }) = function.body.tail.as_deref() else {
            panic!("expected comptime block expression")
        };
        assert!(matches!(body.tail.as_deref(), Some(Expr::List { .. })));
    }

    #[test]
    fn reports_missing_comptime_block() {
        let result = parse("fn squares() { comptime 42 }");
        assert!(!result.diagnostics.is_empty());
    }

    #[test]
    fn parses_unsafe_block_expression() {
        let result = no_errors("fn call_native() { unsafe { c_function() } }");
        let Item::Function(function) = &result.module.items[0] else {
            panic!("expected function")
        };
        let Some(Expr::Unsafe { body, .. }) = function.body.tail.as_deref() else {
            panic!("expected unsafe block expression")
        };
        assert!(matches!(body.tail.as_deref(), Some(Expr::Call { .. })));
    }

    #[test]
    fn reports_missing_unsafe_block() {
        let result = parse("fn call_native() { unsafe 42 }");
        assert!(!result.diagnostics.is_empty());
    }

    #[test]
    fn parses_scope_statement_with_named_handle() {
        let result = no_errors(
            "fn main() {\n  scope workers {\n    let count = 1\n    workers.close()\n  }\n}",
        );
        let Item::Function(function) = &result.module.items[0] else {
            panic!("expected function")
        };
        let Some(Statement::Scope { name, body, .. }) = function.body.statements.first() else {
            panic!("expected scope statement")
        };
        assert_eq!(name, "workers");
        assert_eq!(body.statements.len(), 1);
        assert!(matches!(body.tail.as_deref(), Some(Expr::Call { .. })));
    }

    #[test]
    fn parses_nested_scope_statements() {
        let result = no_errors("fn main() { scope parent { scope child { parent.close() } } }");
        let Item::Function(function) = &result.module.items[0] else {
            panic!("expected function")
        };
        let Some(Statement::Scope { name, body, .. }) = function.body.statements.first() else {
            panic!("expected outer scope")
        };
        assert_eq!(name, "parent");
        let Some(Statement::Scope { name, .. }) = body.statements.first() else {
            panic!("expected nested scope")
        };
        assert_eq!(name, "child");
    }

    #[test]
    fn reports_missing_scope_name() {
        let result = parse("fn main() { scope { } }");
        assert!(!result.diagnostics.is_empty());
    }

    #[test]
    fn parses_parallel_task_tuple_with_optional_limit() {
        let result = no_errors(
            "fn load(id: Int) { parallel(limit: 4) { fetch_user(id), fetch_orders(id) } }",
        );
        let Item::Function(function) = &result.module.items[0] else {
            panic!("expected function")
        };
        let Some(Expr::Parallel { limit, tasks, .. }) = function.body.tail.as_deref() else {
            panic!("expected parallel expression")
        };
        assert!(matches!(limit.as_deref(), Some(Expr::Integer { value, .. }) if value == "4"));
        assert_eq!(tasks.len(), 2);
        assert!(matches!(tasks[0], Expr::Call { .. }));
        assert!(matches!(tasks[1], Expr::Call { .. }));
    }

    #[test]
    fn parses_parallel_tasks_separated_by_newlines() {
        let result =
            no_errors("fn load(id: Int) { parallel {\n  fetch_user(id)\n  fetch_orders(id)\n} }");
        let Item::Function(function) = &result.module.items[0] else {
            panic!("expected function")
        };
        let Some(Expr::Parallel { limit, tasks, .. }) = function.body.tail.as_deref() else {
            panic!("expected parallel expression")
        };
        assert!(limit.is_none());
        assert_eq!(tasks.len(), 2);
    }

    #[test]
    fn parses_bounded_parallel_for_expression() {
        let result =
            no_errors("fn fetch_all(urls: Int) { parallel(limit: 8) for url in urls { url } }");
        let Item::Function(function) = &result.module.items[0] else {
            panic!("expected function")
        };
        let Some(Expr::ParallelFor {
            limit,
            binding,
            iterable,
            body,
            ..
        }) = function.body.tail.as_deref()
        else {
            panic!("expected parallel-for expression")
        };
        assert!(matches!(limit.as_deref(), Some(Expr::Integer { value, .. }) if value == "8"));
        assert_eq!(binding, "url");
        assert!(matches!(iterable.as_ref(), Expr::Name { value, .. } if value == "urls"));
        assert!(matches!(body.tail.as_deref(), Some(Expr::Name { value, .. }) if value == "url"));
    }

    #[test]
    fn parses_unbounded_parallel_for_expression() {
        let result =
            no_errors("fn double_all(items: Int) { parallel for item in items { item * 2 } }");
        let Item::Function(function) = &result.module.items[0] else {
            panic!("expected function")
        };
        let Some(Expr::ParallelFor {
            limit,
            binding,
            body,
            ..
        }) = function.body.tail.as_deref()
        else {
            panic!("expected parallel-for expression")
        };
        assert!(limit.is_none());
        assert_eq!(binding, "item");
        assert!(matches!(body.tail.as_deref(), Some(Expr::Binary { .. })));
    }

    #[test]
    fn reports_empty_parallel_expression() {
        let result = parse("fn f() { parallel { } }");
        assert!(
            result
                .diagnostics
                .iter()
                .any(|diagnostic| diagnostic.code == "E0113")
        );
    }

    #[test]
    fn parses_match_enum_variants_bindings_and_guards() {
        let result = no_errors(
            "fn area(shape: Shape) { match shape { Circle(r) => r * r, Rect(w, h) if w == h => w * w, Rect(w, h) => w * h } }",
        );
        let Item::Function(function) = &result.module.items[0] else {
            panic!("expected function")
        };
        let Some(Expr::Match { arms, .. }) = function.body.tail.as_deref() else {
            panic!("expected match expression")
        };
        assert_eq!(arms.len(), 3);
        assert!(
            matches!(arms[0].pattern, Pattern::Variant { ref name, ref arguments, .. } if name == "Circle" && arguments.len() == 1)
        );
        assert!(arms[1].guard.is_some());
        assert!(
            matches!(arms[2].pattern, Pattern::Variant { ref name, ref arguments, .. } if name == "Rect" && arguments.len() == 2)
        );
    }

    #[test]
    fn parses_negative_numeric_and_newline_separated_match_patterns() {
        let result = no_errors(
            "fn classify(value: Int) { match value {\n  -1 => \"negative one\"\n  0 => \"zero\"\n  _ => \"other\"\n} }",
        );
        let Item::Function(function) = &result.module.items[0] else {
            panic!("expected function")
        };
        let Some(Expr::Match { arms, .. }) = function.body.tail.as_deref() else {
            panic!("expected match expression")
        };
        assert_eq!(arms.len(), 3);
        assert!(matches!(&arms[0].pattern, Pattern::Integer { value, .. } if value == "-1"));
        assert!(matches!(&arms[1].pattern, Pattern::Integer { value, .. } if value == "0"));
        assert!(matches!(arms[2].pattern, Pattern::Wildcard { .. }));
    }

    #[test]
    fn parses_literal_tuple_and_wildcard_match_patterns() {
        let result = no_errors(
            "fn classify(value: Int) { match value { 0 => \"zero\", (1, 2) => \"pair\", _ => \"other\" } }",
        );
        let Item::Function(function) = &result.module.items[0] else {
            panic!("expected function")
        };
        let Some(Expr::Match { arms, .. }) = function.body.tail.as_deref() else {
            panic!("expected match expression")
        };
        assert!(matches!(arms[0].pattern, Pattern::Integer { .. }));
        assert!(matches!(arms[1].pattern, Pattern::Tuple { .. }));
        assert!(matches!(arms[2].pattern, Pattern::Wildcard { .. }));
    }

    #[test]
    fn parses_parenthesized_lambdas_with_typed_and_inout_parameters() {
        let result = no_errors("fn main() { let add = (x: Int, inout y: Int,) => x + y }");
        let Item::Function(function) = &result.module.items[0] else {
            panic!("expected function")
        };
        let Statement::Let {
            value: Expr::Lambda { parameters, .. },
            ..
        } = &function.body.statements[0]
        else {
            panic!("expected parenthesized lambda binding")
        };
        assert_eq!(parameters.len(), 2);
        assert_eq!(parameters[0].name, "x");
        assert!(parameters[0].ty.is_some());
        assert_eq!(parameters[1].name, "y");
        assert!(parameters[1].inout);
    }

    #[test]
    fn parses_zero_parameter_parenthesized_lambda() {
        let result = no_errors("fn main() { let value = () => 42 }");
        let Item::Function(function) = &result.module.items[0] else {
            panic!("expected function")
        };
        let Statement::Let {
            value: Expr::Lambda { parameters, .. },
            ..
        } = &function.body.statements[0]
        else {
            panic!("expected zero-parameter lambda")
        };
        assert!(parameters.is_empty());
    }

    #[test]
    fn malformed_program_corpus_produces_clear_diagnostics() {
        let fragments = [
            "@",
            "let = 1",
            "if { 1 }",
            "match item { Some( => 1 }",
            "parallel { }",
            "unsafe 1",
            "comptime 1",
            "scope { }",
            "1 < 2 < 3",
            "call(",
        ];
        for index in 0..50 {
            let fragment = fragments[index % fragments.len()];
            let source = format!("fn malformed_{index}() {{ {fragment} }}");
            let result = parse(&source);
            assert!(
                !result.diagnostics.is_empty(),
                "expected diagnostics for case {index}: {source}"
            );
            for diagnostic in &result.diagnostics {
                assert!(!diagnostic.code.is_empty());
                assert!(!diagnostic.message.trim().is_empty());
                for label in &diagnostic.labels {
                    assert!(label.span.start <= label.span.end);
                    assert!(label.span.end <= source.len());
                    assert!(source.is_char_boundary(label.span.start));
                    assert!(source.is_char_boundary(label.span.end));
                }
            }
        }
    }

    #[test]
    fn parser_survives_deterministic_utf8_fuzz_corpus() {
        let fragments = [
            "fn",
            "(",
            ")",
            "{",
            "}",
            "[",
            "]",
            "=",
            "=>",
            ":",
            ",",
            "if",
            "match",
            "let",
            "@",
            "🧪",
            "# note\n",
            r#""text""#,
        ];
        let mut state = 0xA57A_2026_u64;
        for _case in 0..500 {
            let mut source = String::new();
            for _part in 0..24 {
                state ^= state << 13;
                state ^= state >> 7;
                state ^= state << 17;
                source.push_str(fragments[(state as usize) % fragments.len()]);
                source.push(' ');
            }
            let _ = parse(&source);
        }
    }

    #[test]
    fn parses_record_and_enum_module_declarations() {
        let result = no_errors(
            r#"pub type Point { x: Int, y: Int }
enum Option<T> { Some(T), None }"#,
        );
        assert!(
            matches!(&result.module.items[0], Item::Type(decl) if decl.is_public && decl.fields.len() == 2)
        );
        assert!(
            matches!(&result.module.items[1], Item::Enum(decl) if decl.variants.len() == 2 && decl.generics.len() == 1)
        );
    }

    #[test]
    fn parses_trait_and_impl_module_declarations() {
        let result = no_errors(
            r#"trait Display { fn display(self: Self) -> String }
impl Display for Point { fn display(self: Self) -> String { "point" } }"#,
        );
        assert!(matches!(&result.module.items[0], Item::Trait(decl) if decl.functions.len() == 1));
        assert!(
            matches!(&result.module.items[1], Item::Impl(decl) if decl.trait_name.as_deref() == Some("Display") && decl.methods.len() == 1)
        );
    }

    #[test]
    fn parses_catch_expression_with_error_binding_and_handler() {
        let result = parse("fn main() -> Int { read()? catch err { 0 } }");
        assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
        let Item::Function(function) = &result.module.items[0] else {
            panic!("expected function declaration");
        };
        assert!(matches!(
            function.body.tail.as_deref(),
            Some(Expr::Catch { binding, .. }) if binding == "err"
        ));
    }

    #[test]
    fn reports_missing_catch_error_binding() {
        let result = parse("fn main() { read() catch { 0 } }");
        assert!(
            result
                .diagnostics
                .iter()
                .any(|diagnostic| diagnostic.code == "E0001" || diagnostic.code == "E0101"),
            "{:?}",
            result.diagnostics
        );
    }

    #[test]
    fn parses_catch_after_a_complete_binary_expression() {
        let result = parse("fn main() -> Int { read() + 1 catch err { 0 } }");
        assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
        let Item::Function(function) = &result.module.items[0] else {
            panic!("expected function declaration");
        };
        assert!(
            matches!(function.body.tail.as_deref(), Some(Expr::Catch { value, .. }) if matches!(value.as_ref(), Expr::Binary { .. }))
        );
    }

    #[test]
    fn parses_qualified_imported_type_and_trait_object_names() {
        let result = no_errors("fn consume(value: models.Point, renderer: dyn ui.Display) {}");
        let Item::Function(function) = &result.module.items[0] else {
            panic!("expected function declaration");
        };
        assert!(matches!(
            &function.parameters[0].ty.kind,
            TypeKind::Named { name, arguments } if name == "models.Point" && arguments.is_empty()
        ));
        assert!(matches!(
            &function.parameters[1].ty.kind,
            TypeKind::DynamicTrait { name } if name == "ui.Display"
        ));
    }

    #[test]
    fn parses_module_imports_and_external_blocks() {
        let result = no_errors(
            r#"use std.io as io
use python "math" as math
extern "C" { fn puts(value: Ptr) -> Int }"#,
        );
        assert!(
            matches!(&result.module.items[0], Item::Use(decl) if decl.module_path == ["std", "io"] && decl.alias.as_deref() == Some("io"))
        );
        assert!(
            matches!(&result.module.items[1], Item::Use(decl) if decl.python_library.as_deref() == Some("math"))
        );
        assert!(matches!(&result.module.items[2], Item::Extern(decl) if decl.functions.len() == 1));
    }
}
