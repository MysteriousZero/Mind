use super::super::dialect::SqlDialect;
use super::super::lexer::{RawLexemeKind, next_lexeme};

pub(super) enum TokenKind {
    Word(String),
    Number(String),
    StringLiteral(String),
    QuotedIdent(String),
    LineComment(String),
    BlockComment(String),
    Operator(String),
    TypeCast,
    LBracket,
    RBracket,
    LParen,
    RParen,
    Comma,
    Semicolon,
    Dot,
}

fn scan_number_literal(input: &str, start: usize) -> usize {
    let bytes = input.as_bytes();
    let mut i = start + 1;
    while i < bytes.len()
        && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'.' || bytes[i] == b'_')
    {
        i += 1;
    }
    i
}

fn scan_operator(input: &str, start: usize) -> (String, usize) {
    let rest = &input[start..];
    for multi in [
        "->>", "#>>", "!~*", "->", "#>", "<=", ">=", "<>", "!=", "||", ":=", "@>", "<@", "~*",
        "!~", "&&",
    ] {
        if rest.starts_with(multi) {
            return (multi.to_string(), start + multi.len());
        }
    }
    let ch = rest.chars().next().unwrap();
    (ch.to_string(), start + ch.len_utf8())
}

pub(super) fn tokenize(dialect: SqlDialect, input: &str) -> Vec<TokenKind> {
    let mut tokens = Vec::new();
    let bytes = input.as_bytes();
    let mut i = 0usize;

    while i < input.len() {
        if bytes[i].is_ascii_digit() {
            let end = scan_number_literal(input, i);
            tokens.push(TokenKind::Number(input[i..end].to_string()));
            i = end;
            continue;
        }

        let lex = next_lexeme(dialect, input, i);
        match lex.kind {
            RawLexemeKind::Whitespace => {}
            RawLexemeKind::LineComment => {
                tokens.push(TokenKind::LineComment(
                    input[lex.start..lex.end].trim_end().to_string(),
                ));
            }
            RawLexemeKind::BlockComment => {
                tokens.push(TokenKind::BlockComment(
                    input[lex.start..lex.end].to_string(),
                ));
            }
            RawLexemeKind::StringLiteral => {
                tokens.push(TokenKind::StringLiteral(
                    input[lex.start..lex.end].to_string(),
                ));
            }
            RawLexemeKind::QuotedIdent => {
                tokens.push(TokenKind::QuotedIdent(
                    input[lex.start..lex.end].to_string(),
                ));
            }
            RawLexemeKind::Word => {
                tokens.push(TokenKind::Word(input[lex.start..lex.end].to_string()));
            }
            RawLexemeKind::Dot => tokens.push(TokenKind::Dot),
            RawLexemeKind::Comma => tokens.push(TokenKind::Comma),
            RawLexemeKind::LParen => tokens.push(TokenKind::LParen),
            RawLexemeKind::RParen => tokens.push(TokenKind::RParen),
            RawLexemeKind::LBracket => tokens.push(TokenKind::LBracket),
            RawLexemeKind::RBracket => tokens.push(TokenKind::RBracket),
            RawLexemeKind::Semicolon => tokens.push(TokenKind::Semicolon),
            RawLexemeKind::TypeCast => tokens.push(TokenKind::TypeCast),
            RawLexemeKind::Punct => {
                let (op, op_end) = scan_operator(input, lex.start);
                tokens.push(TokenKind::Operator(op));
                i = op_end;
                continue;
            }
        }
        i = lex.end;
    }

    tokens
}

pub(super) fn push_indent(out: &mut String, indent_level: usize) {
    for _ in 0..indent_level {
        out.push_str("    ");
    }
}

pub(super) fn ensure_newline(out: &mut String, indent_level: usize) {
    while out.ends_with(' ') {
        out.pop();
    }
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
    if !out.is_empty() {
        push_indent(out, indent_level);
    }
}

pub(super) fn upper_word(token: Option<&TokenKind>) -> Option<String> {
    match token {
        Some(TokenKind::Word(word)) => Some(word.to_ascii_uppercase()),
        _ => None,
    }
}
