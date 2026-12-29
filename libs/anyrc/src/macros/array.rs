use super::*;

/// Keep the original argument positions. Re-lexing a synthetic array would
/// give unrelated length expressions the same offsets in different calls.
pub(super) fn parse(args: &[TokenTree], span: Span, interner: &mut Interner) -> Expr {
    let mut tokens = vec![Token {
        kind: TokenKind::LBracket,
        span: Span::new(span.start(), span.start()),
    }];
    append_args(&mut tokens, args);
    let end = Span::new(span.end(), span.end());
    tokens.push(Token { kind: TokenKind::RBracket, span: end });
    tokens.push(Token { kind: TokenKind::Eof, span: end });
    Parser::from_tokens(tokens, interner).parse_expr()
}

fn append_args(tokens: &mut Vec<Token>, args: &[TokenTree]) {
    for arg in args {
        match arg {
            TokenTree::Token(token) => tokens.push(token.clone()),
            TokenTree::Delimited(delim, inner) => {
                let (open, close) = match delim {
                    Delimiter::Paren => (TokenKind::LParen, TokenKind::RParen),
                    Delimiter::Bracket => (TokenKind::LBracket, TokenKind::RBracket),
                    Delimiter::Brace => (TokenKind::LBrace, TokenKind::RBrace),
                };
                delimiter(tokens, open);
                append_args(tokens, inner);
                delimiter(tokens, close);
            }
        }
    }
}

// Token trees discard delimiter positions. Anchor these synthetic tokens at
// the previous boundary without changing the spans of the tokens inside.
fn delimiter(tokens: &mut Vec<Token>, kind: TokenKind) {
    let at = tokens.last().unwrap().span.end();
    tokens.push(Token { kind, span: Span::new(at, at) });
}
