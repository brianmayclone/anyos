//! Parser for well-formed XML documents. https://www.w3.org/TR/xml/
//! Names keep their case. Document type declarations and processing
//! instructions are skipped.

use crate::dom::{Attr, Dom, NodeType, Tag};
use alloc::{collections::BTreeMap, format, string::String, vec::Vec};

/// An element node that remembers the exact spelling of its name.
pub(crate) fn element(name: &str, mut attrs: Vec<Attr>) -> NodeType {
    attrs.push(Attr { name: String::from("\x00"), value: String::from(name) });
    NodeType::Element { tag: Tag::from_str(name), attrs }
}

fn is_name(byte: u8) -> bool {
    byte >= 0x80 || byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b':' | b'-' | b'.')
}

struct Reader<'a> {
    text: &'a str,
    at: usize,
}

impl<'a> Reader<'a> {
    fn rest(&self) -> &'a str {
        &self.text[self.at..]
    }

    fn eat(&mut self, token: &str) -> bool {
        let found = self.rest().starts_with(token);
        if found {
            self.at += token.len();
        }
        found
    }

    fn space(&mut self) {
        self.at += self.rest().bytes().take_while(u8::is_ascii_whitespace).count();
    }

    /// Everything before `end`, which is consumed as well.
    fn until(&mut self, end: &str) -> Result<&'a str, String> {
        let length = self.rest().find(end).ok_or_else(|| self.error(&format!("missing {end}")))?;
        let text = &self.rest()[..length];
        self.at += length + end.len();
        Ok(text)
    }

    fn name(&mut self) -> Result<&'a str, String> {
        let length = self.rest().bytes().take_while(|&byte| is_name(byte)).count();
        let name = &self.rest()[..length];
        if length == 0 || matches!(name.as_bytes()[0], b'0'..=b'9' | b'-' | b'.') {
            return Err(self.error("invalid name"));
        }
        self.at += length;
        Ok(name)
    }

    fn error(&self, message: &str) -> String {
        let line = self.text.as_bytes()[..self.at].iter().filter(|&&byte| byte == b'\n').count() + 1;
        format!("error on line {line}: {message}")
    }

    fn decode(&self, text: &str) -> Result<String, String> {
        let mut out = String::with_capacity(text.len());
        let mut parts = text.split('&');
        out.push_str(parts.next().unwrap_or(""));
        for part in parts {
            let (name, rest) = part.split_once(';').ok_or_else(|| self.error("a reference needs a semicolon"))?;
            let letter = match name {
                "lt" => Some('<'),
                "gt" => Some('>'),
                "amp" => Some('&'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                _ => name.strip_prefix('#').and_then(|number| match number.strip_prefix('x') {
                    Some(hex) => u32::from_str_radix(hex, 16).ok(),
                    None => number.parse().ok(),
                }).and_then(char::from_u32),
            };
            out.push(letter.ok_or_else(|| self.error(&format!("entity '{name}' is not defined")))?);
            out.push_str(rest);
        }
        Ok(out)
    }
}

/// The tree, whose first node is the root element, and the comments in it.
pub(crate) fn parse(source: &str) -> Result<(Dom, BTreeMap<usize, String>), String> {
    let mut reader = Reader { text: source.trim_start_matches('\u{feff}'), at: 0 };
    let mut dom = Dom::new();
    let mut open: Vec<(usize, &str)> = Vec::new();
    while !reader.rest().is_empty() {
        let parent = open.last().map(|(id, _)| *id);
        if reader.eat("<!--") {
            let text = reader.until("-->")?;
            if parent.is_some() {
                dom.add_node(NodeType::Comment(text.into()), parent);
            }
        } else if reader.eat("<![CDATA[") {
            let text = reader.until("]]>")?;
            if parent.is_none() {
                return Err(reader.error("text outside of the root element"));
            }
            dom.add_node(NodeType::Text(text.into()), parent);
        } else if reader.eat("<?") {
            reader.until("?>")?;
        } else if reader.eat("<!DOCTYPE") {
            // An internal subset stands in brackets.
            let end = reader.rest().find('>').unwrap_or(0);
            if reader.rest()[..end].contains('[') {
                reader.until("]")?;
            }
            reader.until(">")?;
        } else if reader.eat("</") {
            let name = reader.name()?;
            reader.space();
            if !reader.eat(">") || open.pop().is_none_or(|(_, expected)| expected != name) {
                return Err(reader.error(&format!("unexpected end of '{name}'")));
            }
        } else if reader.eat("<") {
            if parent.is_none() && !dom.nodes.is_empty() {
                return Err(reader.error("only one root element is allowed"));
            }
            let name = reader.name()?;
            let mut attrs: Vec<Attr> = Vec::new();
            let closed = loop {
                let before = reader.at;
                reader.space();
                if reader.eat("/>") {
                    break true;
                }
                if reader.eat(">") {
                    break false;
                }
                if reader.at == before {
                    return Err(reader.error("attributes need a space between them"));
                }
                let key = reader.name()?;
                reader.space();
                if !reader.eat("=") {
                    return Err(reader.error(&format!("attribute '{key}' has no value")));
                }
                reader.space();
                let quote = if reader.eat("\"") { "\"" } else if reader.eat("'") { "'" } else {
                    return Err(reader.error("an attribute value needs quotes"));
                };
                let value = reader.until(quote)?;
                if value.contains('<') || attrs.iter().any(|attr| attr.name == key) {
                    return Err(reader.error(&format!("attribute '{key}' is invalid")));
                }
                let value = reader.decode(value)?;
                attrs.push(Attr { name: key.into(), value });
            };
            let id = dom.add_node(element(name, attrs), parent);
            if !closed {
                open.push((id, name));
            }
        } else {
            let length = reader.rest().find('<').unwrap_or(reader.rest().len());
            let text = reader.decode(&reader.rest()[..length])?;
            reader.at += length;
            if parent.is_some() {
                dom.add_node(NodeType::Text(text), parent);
            } else if !text.trim().is_empty() {
                return Err(reader.error("text outside of the root element"));
            }
        }
    }
    if !open.is_empty() || dom.nodes.is_empty() {
        return Err(reader.error("the document is incomplete"));
    }
    Ok((dom, BTreeMap::new()))
}

#[test]
fn well_formed_markup_becomes_a_tree() {
    let source = "<?xml version='1.0'?><!DOCTYPE a [<!ENTITY b 'c>'>]>\n<A x:y='1&amp;2'><!--n--><Item/>t&#x41;<![CDATA[<b>]]></A>\n";
    let (dom, _) = parse(source).unwrap();
    assert_eq!(dom.raw_tag_name(0), Some("A"));
    assert_eq!(dom.attr(0, "x:y"), Some("1&2"));
    assert_eq!(dom.nodes[0].children.len(), 4);
    assert_eq!(dom.text_content(0), "tA<b>");
    for broken in ["", "<a>", "<a></b>", "<a/><b/>", "<a b=1/>", "<a>&nope;</a>", "x", "<a b='1' b='2'/>"] {
        assert!(parse(broken).is_err(), "{broken}");
    }
}
