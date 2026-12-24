//! A small XML tree that keeps everything it does not understand: comments,
//! blank lines, the order of attributes. A file that is read and written
//! again is the same byte for byte.
use alloc::string::String;
use alloc::vec::Vec;

#[derive(Clone, PartialEq, Debug)]
pub enum Node {
    Element(Element),
    /// Text between elements as it stands in the file, still escaped.
    Text(String),
    /// Comments, declarations and other marks, with their brackets.
    Other(String),
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Element {
    pub name: String,
    attributes: Vec<Attribute>,
    /// Between the last attribute and the end of the tag.
    tail: String,
    /// Between the name and the bracket of the closing tag.
    end_tail: String,
    /// Written as `<name/>`.
    closed: bool,
    pub children: Vec<Node>,
}

#[derive(Clone, PartialEq, Debug)]
struct Attribute {
    /// White space in front, and name, equals sign and quote as written.
    before: String,
    name: String,
    /// From the end of the name to the opening quote.
    middle: String,
    value: String,
    quote: char,
}

/// Deeper files are refused instead of filling the stack.
const MAX_DEPTH: usize = 128;

struct Reader<'a> {
    text: &'a str,
    at: usize,
}

impl<'a> Reader<'a> {
    fn rest(&self) -> &'a str {
        &self.text[self.at..]
    }

    fn take(&mut self, len: usize) -> &'a str {
        let part = &self.rest()[..len];
        self.at += len;
        part
    }

    fn take_while(&mut self, holds: impl Fn(char) -> bool) -> &'a str {
        let len = self.rest().find(|c| !holds(c)).unwrap_or(self.rest().len());
        self.take(len)
    }

    /// Up to and with `end`.
    fn take_through(&mut self, end: &str) -> Option<&'a str> {
        let len = self.rest().find(end)? + end.len();
        Some(self.take(len))
    }

    /// The nodes up to a closing tag or the end of the file.
    fn nodes(&mut self, depth: usize) -> Option<Vec<Node>> {
        let mut nodes = Vec::new();
        loop {
            let rest = self.rest();
            if rest.is_empty() || rest.starts_with("</") {
                return Some(nodes);
            }
            let end = match rest {
                r if r.starts_with("<!--") => "-->",
                r if r.starts_with("<![CDATA[") => "]]>",
                r if r.starts_with("<?") => "?>",
                r if r.starts_with("<!") => ">",
                _ => "",
            };
            nodes.push(if !end.is_empty() {
                Node::Other(self.take_through(end)?.into())
            } else if rest.starts_with('<') {
                Node::Element(self.element(depth)?)
            } else {
                Node::Text(self.take_while(|c| c != '<').into())
            });
        }
    }

    fn element(&mut self, depth: usize) -> Option<Element> {
        if depth == 0 {
            return None;
        }
        self.take(1);
        let mut element = Element { name: self.name()?, ..Element::default() };
        loop {
            let space = self.take_while(char::is_whitespace);
            if self.rest().starts_with("/>") {
                self.take(2);
                element.tail = space.into();
                element.closed = true;
                return Some(element);
            }
            if self.rest().starts_with('>') {
                self.take(1);
                element.tail = space.into();
                break;
            }
            // Attributes stand apart from each other.
            if space.is_empty() {
                return None;
            }
            let name = self.name()?;
            let middle = self.take_while(|c| c.is_whitespace() || c == '=');
            if middle.trim() != "=" {
                return None;
            }
            let quote = self.rest().chars().next().filter(|c| matches!(c, '"' | '\''))?;
            self.take(1);
            let value = self.take_while(|c| c != quote);
            if value.contains('<') || self.rest().is_empty() {
                return None;
            }
            self.take(1);
            element.attributes.push(Attribute {
                before: space.into(),
                name,
                middle: middle.into(),
                value: value.into(),
                quote,
            });
        }
        element.children = self.nodes(depth - 1)?;
        if !self.rest().starts_with("</") {
            return None;
        }
        self.take(2);
        if self.name()? != element.name {
            return None;
        }
        element.end_tail = self.take_while(char::is_whitespace).into();
        self.rest().starts_with('>').then(|| self.take(1))?;
        Some(element)
    }

    fn name(&mut self) -> Option<String> {
        let name = self.take_while(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | ':' | '.'));
        (!name.is_empty()).then(|| name.into())
    }
}

/// None when the text is not well-formed. Such a file stays text.
pub fn read(text: &str) -> Option<Vec<Node>> {
    let mut reader = Reader { text, at: 0 };
    let nodes = reader.nodes(MAX_DEPTH)?;
    let roots = nodes.iter().filter(|n| matches!(n, Node::Element(_))).count();
    (reader.rest().is_empty() && roots == 1).then_some(nodes)
}

pub fn write(nodes: &[Node]) -> String {
    let mut out = String::new();
    nodes.iter().for_each(|node| node.write(&mut out));
    out
}

impl Node {
    fn write(&self, out: &mut String) {
        match self {
            Node::Element(element) => element.write(out),
            Node::Text(text) | Node::Other(text) => out.push_str(text),
        }
    }

    pub fn element(&self) -> Option<&Element> {
        match self {
            Node::Element(element) => Some(element),
            _ => None,
        }
    }

    pub fn element_mut(&mut self) -> Option<&mut Element> {
        match self {
            Node::Element(element) => Some(element),
            _ => None,
        }
    }
}

impl Element {
    pub fn new(name: &str) -> Self {
        Self { name: name.into(), closed: true, ..Self::default() }
    }

    pub fn with(mut self, name: &str, value: &str) -> Self {
        self.set_attribute(name, value);
        self
    }

    fn write(&self, out: &mut String) {
        out.push('<');
        out.push_str(&self.name);
        for a in &self.attributes {
            out.extend([a.before.as_str(), &a.name, &a.middle]);
            out.push(a.quote);
            out.push_str(&a.value);
            out.push(a.quote);
        }
        out.push_str(&self.tail);
        if self.closed && self.children.is_empty() {
            return out.push_str("/>");
        }
        out.push('>');
        self.children.iter().for_each(|child| child.write(out));
        out.extend(["</", &self.name, &self.end_tail, ">"]);
    }

    pub fn attribute(&self, name: &str) -> Option<String> {
        self.attributes.iter().find(|a| a.name == name).map(|a| unescape(&a.value))
    }

    pub fn set_attribute(&mut self, name: &str, value: &str) {
        let value = escape(value);
        match self.attributes.iter_mut().find(|a| a.name == name) {
            Some(a) if a.value == value => {}
            // Escaped text holds neither kind of quote.
            Some(a) => a.value = value,
            None => self.attributes.push(Attribute {
                before: " ".into(),
                name: name.into(),
                middle: "=".into(),
                value,
                quote: '"',
            }),
        }
    }

    pub fn remove_attribute(&mut self, name: &str) {
        self.attributes.retain(|a| a.name != name);
    }

    /// Adds an element on a line of its own. The depth is set when the whole
    /// comes to its place.
    pub fn push_line(&mut self, element: Element) {
        if self.children.is_empty() {
            self.children.push(Node::Text("\n".into()));
        }
        self.children.extend([Node::Element(element), Node::Text("\n".into())]);
    }

    pub fn elements(&self) -> impl Iterator<Item = &Element> {
        self.children.iter().filter_map(Node::element)
    }

    /// The text directly inside, without its marks.
    pub fn text(&self) -> String {
        let mut text = String::new();
        for child in &self.children {
            match child {
                Node::Text(part) => text.push_str(&unescape(part)),
                Node::Other(part) => {
                    let data = part.strip_prefix("<![CDATA[").and_then(|p| p.strip_suffix("]]>"));
                    text.push_str(data.unwrap_or(""));
                }
                Node::Element(_) => {}
            }
        }
        text
    }

    pub fn set_text(&mut self, text: &str) {
        if self.text() != text {
            self.children = Vec::from([Node::Text(escape(text))]);
        }
    }
}

fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c => out.push(c),
        }
    }
    out
}

fn unescape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find('&') {
        out.push_str(&rest[..start]);
        rest = &rest[start..];
        let end = rest.find(';').unwrap_or(0);
        let c = match rest.get(1..end).unwrap_or("") {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            code => match (code.strip_prefix("#x"), code.strip_prefix('#')) {
                (Some(hex), _) => u32::from_str_radix(hex, 16).ok().and_then(char::from_u32),
                (_, Some(number)) => number.parse().ok().and_then(char::from_u32),
                _ => None,
            },
        };
        // An unknown name stays as it is.
        out.push(c.unwrap_or('&'));
        rest = &rest[if c.is_some() { end + 1 } else { 1 }..];
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = "<?xml version='1.0'?>\n<!-- made by hand -->\n<interface >\n\t<requires lib=\"gtk\"  version = '4.0'/>\n  <object class=\"GtkLabel\"\n          id=\"a\">\n    <property name=\"label\">Fish &amp; &#67;hips &nbsp;</property>\n    <x></x>\n  </object >\n</interface>\n";

    fn first(nodes: &mut [Node]) -> &mut Element {
        nodes.iter_mut().find_map(Node::element_mut).unwrap()
    }

    #[test]
    fn a_file_stays_the_same() {
        assert_eq!(write(&read(FILE).unwrap()), FILE);
    }

    #[test]
    fn values_are_read_and_only_changes_written() {
        let mut nodes = read(FILE).unwrap();
        let object = first(&mut nodes).children.iter_mut().filter_map(Node::element_mut).nth(1).unwrap();
        assert_eq!(object.attribute("id").as_deref(), Some("a"));
        let label = object.children.iter_mut().find_map(Node::element_mut).unwrap();
        assert_eq!(label.text(), "Fish & Chips &nbsp;");
        label.set_text("Fish & Chips &nbsp;");
        assert_eq!(write(&nodes), FILE);
        let object = first(&mut nodes).children.iter_mut().filter_map(Node::element_mut).nth(1).unwrap();
        object.set_attribute("id", "\"b\" <c>");
        assert_eq!(object.attribute("id").as_deref(), Some("\"b\" <c>"));
        assert_eq!(write(&nodes), FILE.replace("id=\"a\"", "id=\"&quot;b&quot; &lt;c&gt;\""));
    }

    #[test]
    fn broken_files_are_refused() {
        for text in ["", "text", "<a>", "<a></b>", "<a b></a>", "<a b=\"1\"c=\"2\"/>", "<a b=\"1/>", "<a/><b/>", "<a", "</a>", "<!-- <a/>", "<a>&#xD800;</a>x</a>"] {
            assert!(read(text).is_none(), "{text}");
        }
        assert!(read(&"<a>".repeat(100_000)).is_none());
        // A character that does not exist stays as written.
        assert_eq!(first(&mut read("<a>&#xD800;</a>").unwrap()).text(), "&#xD800;");
    }
}
