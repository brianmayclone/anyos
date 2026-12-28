//! Destructuring patterns.
use super::*;

impl Parser {
    pub(super) fn parse_binding_pattern(&mut self) -> Pattern {
        match self.peek() {
            TokenKind::LBracket => self.parse_array_pattern(),
            TokenKind::LBrace => self.parse_object_pattern(),
            _ => {
                let name = self.ident_str();
                if name == "_error_" {
                    self.syntax_error("Expected the name of a variable");
                }
                Pattern::Ident(name)
            }
        }
    }

    pub(super) fn parse_array_pattern(&mut self) -> Pattern {
        self.expect(&TokenKind::LBracket);
        let mut elements = Vec::new();
        while !matches!(self.peek(), TokenKind::RBracket | TokenKind::Eof) {
            if self.eat(&TokenKind::Comma) {
                elements.push(None);
                continue;
            }
            // Rest element: `...binding` — must be last, no initializer
            if self.eat(&TokenKind::DotDotDot) {
                let inner = self.parse_binding_pattern();
                // Rest element cannot have a default initializer: [...x = val] is a SyntaxError
                if matches!(self.peek(), TokenKind::Eq) {
                    self.syntax_error("Rest element may not have a default initializer");
                }
                elements.push(Some(Pattern::Rest(Box::new(inner))));
                // Rest must be last — if there are more elements, that's a SyntaxError
                if self.eat(&TokenKind::Comma) {
                    if !matches!(self.peek(), TokenKind::RBracket) {
                        self.syntax_error("Rest element must be last element");
                    }
                }
                break;
            }
            let pat = self.parse_binding_pattern();
            let pat = if self.eat(&TokenKind::Eq) {
                let def = self.parse_assignment_expr();
                Pattern::Assign(Box::new(pat), Box::new(def))
            } else {
                pat
            };
            elements.push(Some(pat));
            if !self.eat(&TokenKind::Comma) {
                break;
            }
        }
        self.expect(&TokenKind::RBracket);
        Pattern::Array(elements)
    }

    pub(super) fn parse_object_pattern(&mut self) -> Pattern {
        self.expect(&TokenKind::LBrace);
        let mut props = Vec::new();
        while !matches!(self.peek(), TokenKind::RBrace | TokenKind::Eof) {
            // Rest element: `...binding` — must be last
            if self.eat(&TokenKind::DotDotDot) {
                let inner = self.parse_binding_pattern();
                // Use empty key as sentinel; compiler checks Pattern::Rest on value
                props.push(ObjPatProp {
                    key: String::new(),
                    computed: None,
                    value: Pattern::Rest(Box::new(inner)),
                });
                self.eat(&TokenKind::Comma);
                break;
            }
            let (key, computed) = self.pattern_prop_key();
            let value = if self.eat(&TokenKind::Colon) {
                self.parse_binding_pattern()
            } else {
                Pattern::Ident(key.clone())
            };
            let value = if self.eat(&TokenKind::Eq) {
                let def = self.parse_assignment_expr();
                Pattern::Assign(Box::new(value), Box::new(def))
            } else {
                value
            };
            props.push(ObjPatProp {
                key,
                computed,
                value,
            });
            if !self.eat(&TokenKind::Comma) {
                break;
            }
        }
        self.expect(&TokenKind::RBrace);
        Pattern::Object(props)
    }

    /// Any word is a property name, also those that are no names of variables.
    pub(super) fn property_name(&mut self) -> String {
        let word = match self.peek() {
            TokenKind::Bool(true) => "true",
            TokenKind::Bool(false) => "false",
            TokenKind::Null => "null",
            _ => return self.ident_str(),
        };
        self.pos += 1;
        word.into()
    }

    pub(super) fn pattern_prop_key(&mut self) -> (String, Option<Expr>) {
        match self.peek().clone() {
            TokenKind::LBracket => {
                self.pos += 1;
                let expr = self.parse_expression();
                self.expect(&TokenKind::RBracket);
                (String::new(), Some(expr))
            }
            TokenKind::String(s) => {
                self.pos += 1;
                (s, None)
            }
            TokenKind::Number(n) => {
                self.pos += 1;
                let int_n = n as i64;
                let key = if n == int_n as f64 {
                    alloc::format!("{}", int_n)
                } else {
                    alloc::format!("{}", n)
                };
                (key.into(), None)
            }
            _ => (self.property_name(), None),
        }
    }
}
