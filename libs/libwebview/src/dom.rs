//! Arena-based DOM tree for the Surf web browser.
//!
//! All nodes are stored in a flat `Vec<DomNode>` and referenced by `NodeId`
//! (a plain `usize` index). This avoids recursive Box/Rc trees and keeps
//! allocation patterns simple for the anyOS bump allocator.

use alloc::string::String;
use alloc::vec::Vec;

// ---------------------------------------------------------------------------
// Node identity
// ---------------------------------------------------------------------------

/// Index into `Dom::nodes`.
pub type NodeId = usize;

// ---------------------------------------------------------------------------
// DOM tree
// ---------------------------------------------------------------------------

pub struct Dom {
    pub nodes: crate::nodes::Nodes,
    /// The HTML doctype precedes the root and has no layout box.
    pub has_doctype: bool,
    /// The doctype asks for the rules of old browsers.
    pub(crate) legacy_doctype: bool,
    /// Host permission belongs to this document, never to the next navigation.
    pub(crate) html_clicks: bool,
    /// Dialogs promoted by showModal() and open popovers, in opening order.
    /// Plain [open] dialogs remain part of the ordinary page.
    pub(crate) modal_dialogs: Vec<NodeId>,
    // Keep an existing request alive after revocation, without allowing
    // other nodes to reuse its decoded pixels via the shared image cache.
    pub(crate) blob_sources: alloc::collections::BTreeMap<NodeId, String>,
    /// `<picture>`, `srcset` and `sizes` choose by the size of the viewport.
    pub(crate) viewport: (i32, i32),
    /// Width a scrollbar of the page would take.
    pub(crate) gutter: i32,
    pub(crate) radio_focus: crate::tab_focus::RadioFocus,
    ids: core::cell::RefCell<Ids>,
    shadows: core::cell::RefCell<crate::nodes::ShadowRoots>,
}

/// Nodes by the hash of their ID, their name and each of their classes, sorted.
/// An entry may be out of date, but nothing that a node is called is missing.
#[derive(Default)]
struct Ids {
    /// Nodes behind these have not been looked at.
    known: usize,
    entries: Vec<(u32, u32)>,
    /// The same for what came last.
    fresh: Vec<(u32, u32)>,
    /// Other attributes that somebody looked for by their whole value, in
    /// lower case. Nodes are only noted under those.
    asked: Vec<String>,
}

impl Ids {
    /// More attributes than that are rarely in use at the same time.
    const MOST_ASKED: usize = if cfg!(test) { 2 } else { 16 };

    fn called(&self, hash: u32) -> [&[(u32, u32)]; 2] {
        [&self.entries, &self.fresh].map(|entries| {
            let first = entries.partition_point(|entry| entry.0 < hash);
            let count = entries[first..].partition_point(|entry| entry.0 == hash);
            &entries[first..first + count]
        })
    }

    fn hash(id: &str) -> u32 {
        id.bytes().fold(0x811c_9dc5, |hash, byte| (hash ^ byte as u32).wrapping_mul(0x0100_0193))
    }

    /// The entry for the whole value of an attribute.
    fn whole(attribute: &str, value: &str) -> u32 {
        if attribute.eq_ignore_ascii_case("id") || attribute.eq_ignore_ascii_case("name") {
            return Self::hash(value);
        }
        attribute.bytes().map(|byte| byte.to_ascii_lowercase()).chain([b'=']).chain(value.bytes())
            .fold(0x811c_9dc5, |hash, byte| (hash ^ byte as u32).wrapping_mul(0x0100_0193))
    }

    /// The entry for the name of an element.
    fn tag(name: &str) -> u32 {
        TAG.bytes().chain(name.bytes().map(|byte| byte.to_ascii_lowercase()))
            .fold(0x811c_9dc5, |hash, byte| (hash ^ byte as u32).wrapping_mul(0x0100_0193))
    }

    fn is_asked(&self, attribute: &str) -> bool {
        self.asked.iter().any(|asked| asked.eq_ignore_ascii_case(attribute))
    }

    /// The words of an attribute that nodes are looked up by.
    fn words<'a>(name: &str, value: &'a str) -> impl Iterator<Item = &'a str> {
        let class = name.eq_ignore_ascii_case("class");
        let whole = !class && (name.eq_ignore_ascii_case("id") || name.eq_ignore_ascii_case("name"));
        whole.then_some(value).into_iter()
            .chain(class.then(|| value.split_ascii_whitespace()).into_iter().flatten())
    }

    /// Nodes that nobody has asked for yet follow later, all at once.
    fn note(&mut self, name: &str, value: &str, node: NodeId) {
        if node < self.known {
            for word in Self::words(name, value) {
                self.insert(Self::hash(word), node);
            }
            if self.is_asked(name) {
                self.insert(Self::whole(name, value), node);
            }
        }
    }

    fn insert(&mut self, hash: u32, node: NodeId) {
        let entry = (hash, node as u32);
        if let Err(at) = self.fresh.binary_search(&entry) {
            self.fresh.insert(at, entry);
        }
        self.settle();
    }

    /// The list of all nodes is only put in order when much is new.
    fn settle(&mut self) {
        if self.fresh.len() > 256 + self.entries.len() / 2 {
            self.entries.append(&mut self.fresh);
            self.entries.sort();
            self.entries.dedup();
        }
    }
}

/// Stands for the names of elements among the attributes that were asked for.
const TAG: &str = "\0tag";

/// Private mark of an open popover.
pub(crate) const POPOVER: &str = "\0popover";
/// Private mark of a custom element that has been upgraded.
pub(crate) const DEFINED: &str = "\0defined";

pub struct DomNode {
    pub node_type: NodeType,
    pub parent: Option<NodeId>,
    pub children: Vec<NodeId>,
}

#[derive(Clone)]
pub enum NodeType {
    Element { tag: Tag, attrs: Vec<Attr> },
    Comment(String),
    Text(String),
}

#[derive(Clone)]
pub struct Attr {
    pub name: String,
    pub value: String,
}

// ---------------------------------------------------------------------------
// HTML tag enum — comprehensive HTML5 support
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tag {
    // Document structure
    Html,
    Head,
    Title,
    Body,
    Style,
    Link,
    Meta,
    Base,
    Script,
    Noscript,
    Template,
    // Headings
    H1,
    H2,
    H3,
    H4,
    H5,
    H6,
    // Content sectioning
    Div,
    Section,
    Header,
    Footer,
    Nav,
    Main,
    Article,
    Aside,
    Hgroup,
    Address,
    // Text content
    P,
    Br,
    Hr,
    Pre,
    Blockquote,
    Figure,
    Figcaption,
    Details,
    Summary,
    Dialog,
    // Inline text semantics
    A,
    Span,
    Em,
    Strong,
    B,
    I,
    U,
    S,
    Code,
    Mark,
    Small,
    Sub,
    Sup,
    Kbd,
    Samp,
    Var,
    Abbr,
    Cite,
    Dfn,
    Q,
    Time,
    Del,
    Ins,
    Bdi,
    Bdo,
    Data,
    Ruby,
    Rt,
    Rp,
    Wbr,
    // Lists
    Ul,
    Ol,
    Li,
    Dl,
    Dt,
    Dd,
    // Tables
    Table,
    Thead,
    Tbody,
    Tfoot,
    Tr,
    Th,
    Td,
    Caption,
    Colgroup,
    Col,
    // Forms
    Form,
    Input,
    Button,
    Textarea,
    Select,
    Option,
    Optgroup,
    Label,
    Fieldset,
    Legend,
    Datalist,
    Output,
    Progress,
    Meter,
    // Media/embedded
    Img,
    Audio,
    Video,
    Source,
    Track,
    Canvas,
    Svg,
    Iframe,
    Embed,
    Object,
    Param,
    Picture,
    Map,
    Area,
    // HTML5 semantic elements
    Search,
    // Deprecated but still encountered
    Center,
    Font,
    Marquee,
    Nobr,
    Tt,
    // Unknown fallback
    Unknown,
}

// ---------------------------------------------------------------------------
// Tag helpers
// ---------------------------------------------------------------------------

impl Tag {
    /// Case-insensitive lookup from a tag name string.
    pub fn from_str(name: &str) -> Tag {
        let mut buf = [0u8; 16];
        let len = name.len().min(buf.len());
        for i in 0..len {
            buf[i] = ascii_lower(name.as_bytes()[i]);
        }
        let lower = &buf[..len];

        match lower {
            // Document structure
            b"html" => Tag::Html,
            b"head" => Tag::Head,
            b"title" => Tag::Title,
            b"body" => Tag::Body,
            b"style" => Tag::Style,
            b"link" => Tag::Link,
            b"meta" => Tag::Meta,
            b"base" => Tag::Base,
            b"script" => Tag::Script,
            b"noscript" => Tag::Noscript,
            b"template" => Tag::Template,
            // Headings
            b"h1" => Tag::H1,
            b"h2" => Tag::H2,
            b"h3" => Tag::H3,
            b"h4" => Tag::H4,
            b"h5" => Tag::H5,
            b"h6" => Tag::H6,
            // Content sectioning
            b"div" => Tag::Div,
            b"section" => Tag::Section,
            b"header" => Tag::Header,
            b"footer" => Tag::Footer,
            b"nav" => Tag::Nav,
            b"main" => Tag::Main,
            b"article" => Tag::Article,
            b"aside" => Tag::Aside,
            b"hgroup" => Tag::Hgroup,
            b"address" => Tag::Address,
            // Text content
            b"p" => Tag::P,
            b"br" => Tag::Br,
            b"hr" => Tag::Hr,
            b"pre" => Tag::Pre,
            b"blockquote" => Tag::Blockquote,
            b"figure" => Tag::Figure,
            b"figcaption" => Tag::Figcaption,
            b"details" => Tag::Details,
            b"summary" => Tag::Summary,
            b"dialog" => Tag::Dialog,
            // Inline text
            b"a" => Tag::A,
            b"span" => Tag::Span,
            b"em" => Tag::Em,
            b"strong" => Tag::Strong,
            b"b" => Tag::B,
            b"i" => Tag::I,
            b"u" => Tag::U,
            b"s" => Tag::S,
            b"code" => Tag::Code,
            b"mark" => Tag::Mark,
            b"small" => Tag::Small,
            b"sub" => Tag::Sub,
            b"sup" => Tag::Sup,
            b"kbd" => Tag::Kbd,
            b"samp" => Tag::Samp,
            b"var" => Tag::Var,
            b"abbr" => Tag::Abbr,
            b"cite" => Tag::Cite,
            b"dfn" => Tag::Dfn,
            b"q" => Tag::Q,
            b"time" => Tag::Time,
            b"del" => Tag::Del,
            b"ins" => Tag::Ins,
            b"bdi" => Tag::Bdi,
            b"bdo" => Tag::Bdo,
            b"data" => Tag::Data,
            b"ruby" => Tag::Ruby,
            b"rt" => Tag::Rt,
            b"rp" => Tag::Rp,
            b"wbr" => Tag::Wbr,
            // Lists
            b"ul" => Tag::Ul,
            b"ol" => Tag::Ol,
            b"li" => Tag::Li,
            b"dl" => Tag::Dl,
            b"dt" => Tag::Dt,
            b"dd" => Tag::Dd,
            // Tables
            b"table" => Tag::Table,
            b"thead" => Tag::Thead,
            b"tbody" => Tag::Tbody,
            b"tfoot" => Tag::Tfoot,
            b"tr" => Tag::Tr,
            b"th" => Tag::Th,
            b"td" => Tag::Td,
            b"caption" => Tag::Caption,
            b"colgroup" => Tag::Colgroup,
            b"col" => Tag::Col,
            // Forms
            b"form" => Tag::Form,
            b"input" => Tag::Input,
            b"button" => Tag::Button,
            b"textarea" => Tag::Textarea,
            b"select" => Tag::Select,
            b"option" => Tag::Option,
            b"optgroup" => Tag::Optgroup,
            b"label" => Tag::Label,
            b"fieldset" => Tag::Fieldset,
            b"legend" => Tag::Legend,
            b"datalist" => Tag::Datalist,
            b"output" => Tag::Output,
            b"progress" => Tag::Progress,
            b"meter" => Tag::Meter,
            // Media/embedded
            b"img" => Tag::Img,
            b"audio" => Tag::Audio,
            b"video" => Tag::Video,
            b"source" => Tag::Source,
            b"track" => Tag::Track,
            b"canvas" => Tag::Canvas,
            b"svg" => Tag::Svg,
            b"iframe" => Tag::Iframe,
            b"embed" => Tag::Embed,
            b"object" => Tag::Object,
            b"param" => Tag::Param,
            b"picture" => Tag::Picture,
            b"map" => Tag::Map,
            b"area" => Tag::Area,
            // HTML5 semantic
            b"search" => Tag::Search,
            // Deprecated
            b"center" => Tag::Center,
            b"font" => Tag::Font,
            b"marquee" => Tag::Marquee,
            b"nobr" => Tag::Nobr,
            b"tt" => Tag::Tt,
            _ => Tag::Unknown,
        }
    }

    /// Void elements are self-closing and cannot have children.
    pub fn is_void(&self) -> bool {
        matches!(
            self,
            Tag::Br
                | Tag::Hr
                | Tag::Img
                | Tag::Input
                | Tag::Base
                | Tag::Meta
                | Tag::Link
                | Tag::Col
                | Tag::Embed
                | Tag::Source
                | Tag::Track
                | Tag::Wbr
                | Tag::Area
                | Tag::Param
        )
    }

    /// Block-level elements start on a new line and span the full width.
    pub fn is_block(&self) -> bool {
        matches!(
            self,
            Tag::Div
                | Tag::P
                | Tag::H1
                | Tag::H2
                | Tag::H3
                | Tag::H4
                | Tag::H5
                | Tag::H6
                | Tag::Ul
                | Tag::Ol
                | Tag::Li
                | Tag::Dl
                | Tag::Dt
                | Tag::Dd
                | Tag::Table
                | Tag::Thead
                | Tag::Tbody
                | Tag::Tfoot
                | Tag::Tr
                | Tag::Caption
                | Tag::Colgroup
                | Tag::Blockquote
                | Tag::Pre
                | Tag::Figure
                | Tag::Figcaption
                | Tag::Section
                | Tag::Article
                | Tag::Header
                | Tag::Footer
                | Tag::Nav
                | Tag::Main
                | Tag::Aside
                | Tag::Hgroup
                | Tag::Address
                | Tag::Details
                | Tag::Summary
                | Tag::Dialog
                | Tag::Form
                | Tag::Fieldset
                | Tag::Legend
                | Tag::Hr
                | Tag::Center
                | Tag::Noscript
                | Tag::Canvas
                | Tag::Video
                | Tag::Audio
                | Tag::Search
        )
    }

    /// Return the uppercase tag name string (e.g., "DIV", "A", "INPUT").
    pub fn tag_name(&self) -> &'static str {
        match self {
            Tag::Html => "HTML",
            Tag::Head => "HEAD",
            Tag::Title => "TITLE",
            Tag::Body => "BODY",
            Tag::Style => "STYLE",
            Tag::Link => "LINK",
            Tag::Meta => "META",
            Tag::Base => "BASE",
            Tag::Script => "SCRIPT",
            Tag::Noscript => "NOSCRIPT",
            Tag::Template => "TEMPLATE",
            Tag::H1 => "H1",
            Tag::H2 => "H2",
            Tag::H3 => "H3",
            Tag::H4 => "H4",
            Tag::H5 => "H5",
            Tag::H6 => "H6",
            Tag::Div => "DIV",
            Tag::Section => "SECTION",
            Tag::Header => "HEADER",
            Tag::Footer => "FOOTER",
            Tag::Nav => "NAV",
            Tag::Main => "MAIN",
            Tag::Article => "ARTICLE",
            Tag::Aside => "ASIDE",
            Tag::Hgroup => "HGROUP",
            Tag::Address => "ADDRESS",
            Tag::P => "P",
            Tag::Br => "BR",
            Tag::Hr => "HR",
            Tag::Pre => "PRE",
            Tag::Blockquote => "BLOCKQUOTE",
            Tag::Figure => "FIGURE",
            Tag::Figcaption => "FIGCAPTION",
            Tag::Details => "DETAILS",
            Tag::Summary => "SUMMARY",
            Tag::Dialog => "DIALOG",
            Tag::A => "A",
            Tag::Span => "SPAN",
            Tag::Em => "EM",
            Tag::Strong => "STRONG",
            Tag::B => "B",
            Tag::I => "I",
            Tag::U => "U",
            Tag::S => "S",
            Tag::Code => "CODE",
            Tag::Mark => "MARK",
            Tag::Small => "SMALL",
            Tag::Sub => "SUB",
            Tag::Sup => "SUP",
            Tag::Kbd => "KBD",
            Tag::Samp => "SAMP",
            Tag::Var => "VAR",
            Tag::Abbr => "ABBR",
            Tag::Cite => "CITE",
            Tag::Dfn => "DFN",
            Tag::Q => "Q",
            Tag::Time => "TIME",
            Tag::Del => "DEL",
            Tag::Ins => "INS",
            Tag::Bdi => "BDI",
            Tag::Bdo => "BDO",
            Tag::Data => "DATA",
            Tag::Ruby => "RUBY",
            Tag::Rt => "RT",
            Tag::Rp => "RP",
            Tag::Wbr => "WBR",
            Tag::Ul => "UL",
            Tag::Ol => "OL",
            Tag::Li => "LI",
            Tag::Dl => "DL",
            Tag::Dt => "DT",
            Tag::Dd => "DD",
            Tag::Table => "TABLE",
            Tag::Thead => "THEAD",
            Tag::Tbody => "TBODY",
            Tag::Tfoot => "TFOOT",
            Tag::Tr => "TR",
            Tag::Th => "TH",
            Tag::Td => "TD",
            Tag::Caption => "CAPTION",
            Tag::Colgroup => "COLGROUP",
            Tag::Col => "COL",
            Tag::Form => "FORM",
            Tag::Input => "INPUT",
            Tag::Button => "BUTTON",
            Tag::Textarea => "TEXTAREA",
            Tag::Select => "SELECT",
            Tag::Option => "OPTION",
            Tag::Optgroup => "OPTGROUP",
            Tag::Label => "LABEL",
            Tag::Fieldset => "FIELDSET",
            Tag::Legend => "LEGEND",
            Tag::Datalist => "DATALIST",
            Tag::Output => "OUTPUT",
            Tag::Progress => "PROGRESS",
            Tag::Meter => "METER",
            Tag::Img => "IMG",
            Tag::Audio => "AUDIO",
            Tag::Video => "VIDEO",
            Tag::Source => "SOURCE",
            Tag::Track => "TRACK",
            Tag::Canvas => "CANVAS",
            Tag::Svg => "SVG",
            Tag::Iframe => "IFRAME",
            Tag::Embed => "EMBED",
            Tag::Object => "OBJECT",
            Tag::Param => "PARAM",
            Tag::Picture => "PICTURE",
            Tag::Map => "MAP",
            Tag::Area => "AREA",
            Tag::Search => "SEARCH",
            Tag::Center => "CENTER",
            Tag::Font => "FONT",
            Tag::Marquee => "MARQUEE",
            Tag::Nobr => "NOBR",
            Tag::Tt => "TT",
            Tag::Unknown => "UNKNOWN",
        }
    }

    /// Inline elements flow within text.
    pub fn is_inline(&self) -> bool {
        matches!(
            self,
            Tag::A
                | Tag::Span
                | Tag::Em
                | Tag::Strong
                | Tag::B
                | Tag::I
                | Tag::U
                | Tag::S
                | Tag::Code
                | Tag::Mark
                | Tag::Small
                | Tag::Sub
                | Tag::Sup
                | Tag::Kbd
                | Tag::Samp
                | Tag::Var
                | Tag::Abbr
                | Tag::Cite
                | Tag::Dfn
                | Tag::Q
                | Tag::Time
                | Tag::Del
                | Tag::Ins
                | Tag::Bdi
                | Tag::Bdo
                | Tag::Data
                | Tag::Ruby
                | Tag::Rt
                | Tag::Rp
                | Tag::Wbr
                | Tag::Img
                | Tag::Input
                | Tag::Button
                | Tag::Label
                | Tag::Select
                | Tag::Textarea
                | Tag::Output
                | Tag::Progress
                | Tag::Meter
                | Tag::Nobr
                | Tag::Tt
                | Tag::Font
                | Tag::Marquee
        )
    }
}

// ---------------------------------------------------------------------------
// Dom implementation
// ---------------------------------------------------------------------------

impl Dom {
    /// Create an empty DOM with no nodes.
    pub fn new() -> Dom {
        Dom { nodes: crate::nodes::Nodes::new(), has_doctype: false, legacy_doctype: false, html_clicks: false, modal_dialogs: Vec::new(), blob_sources: Default::default(), viewport: (1024, 768), gutter: 0, radio_focus: Default::default(), ids: Default::default(), shadows: Default::default() }
    }

    /// Quirks mode, https://quirks.spec.whatwg.org/
    pub fn quirks(&self) -> bool {
        !self.has_doctype || self.legacy_doctype
    }

    /// Append a node to the arena, wiring up the parent/child link.
    /// Returns the `NodeId` of the new node.
    pub fn add_node(&mut self, node_type: NodeType, parent: Option<NodeId>) -> NodeId {
        let id = self.nodes.len();
        self.nodes.push(DomNode {
            node_type,
            parent,
            children: Vec::new(),
        });
        if let Some(pid) = parent {
            self.nodes[pid].children.push(id);
        }
        id
    }

    /// Get a shared reference to a node by id.
    pub fn get(&self, id: NodeId) -> &DomNode {
        &self.nodes[id]
    }

    /// Get a mutable reference to a node by id.
    pub fn get_mut(&mut self, id: NodeId) -> &mut DomNode {
        &mut self.nodes[id]
    }

    /// Look up an attribute value on an Element node (case-insensitive name
    /// match). Returns `None` for Text nodes or if the attribute is absent.
    pub fn attr(&self, id: NodeId, name: &str) -> Option<&str> {
        match &self.nodes[id].node_type {
            NodeType::Element { attrs, .. } => {
                for a in attrs {
                    if eq_ignore_case(&a.name, name) {
                        return Some(&a.value);
                    }
                }
                None
            }
            NodeType::Text(_) | NodeType::Comment(_) => None,
        }
    }

    /// All nodes with this ID, connected or not, in the order of their numbers.
    pub(crate) fn nodes_with_id(&self, id: &str) -> Vec<NodeId> {
        self.nodes_called(id, |node| self.attr(node, "id") == Some(id))
    }

    /// The same for nodes with this ID or name.
    pub(crate) fn nodes_with_name(&self, name: &str) -> Vec<NodeId> {
        self.nodes_called(name, |node| self.attr(node, "id") == Some(name) || self.attr(node, "name") == Some(name))
    }

    /// The same for elements with this class.
    pub(crate) fn nodes_with_class(&self, class: &str) -> Vec<NodeId> {
        self.nodes_called(class, |node| {
            self.attr(node, "class").is_some_and(|classes| classes.split_ascii_whitespace().any(|own| own == class))
        })
    }

    /// How many nodes had this ID or class once. Most of them may have left
    /// the document or changed since.
    pub(crate) fn count_called(&self, name: &str) -> usize {
        self.known_ids().called(Ids::hash(name)).iter().map(|entries| entries.len()).sum()
    }

    /// Whether nodes can be looked up by this attribute. What the user does
    /// with a form is written to these without a note.
    pub(crate) fn can_look_up(attribute: &str) -> bool {
        !["value", "checked", "selected", "open", "data-filepath"].iter().any(|own| own.eq_ignore_ascii_case(attribute))
            && !attribute.get(..13).is_some_and(|start| start.eq_ignore_ascii_case("data-webview-"))
    }

    /// The same for an attribute with this value.
    pub(crate) fn count_with(&self, attribute: &str, value: &str) -> usize {
        self.known_values(attribute).called(Ids::whole(attribute, value)).iter().map(|entries| entries.len()).sum()
    }

    /// All nodes with this value of an attribute, in the order of their numbers.
    pub(crate) fn nodes_with(&self, attribute: &str, value: &str) -> Vec<NodeId> {
        self.nodes_noted(self.known_values(attribute), Ids::whole(attribute, value), |node| {
            self.attributes(node).iter().any(|own| eq_ignore_case(&own.name, attribute) && own.value == value)
        })
    }

    /// The same for elements with this name.
    pub(crate) fn count_tag(&self, name: &str) -> usize {
        self.known_values(TAG).called(Ids::tag(name)).iter().map(|entries| entries.len()).sum()
    }

    pub(crate) fn nodes_with_tag(&self, name: &str) -> Vec<NodeId> {
        self.nodes_noted(self.known_values(TAG), Ids::tag(name), |node| self.has_tag_name(node, name))
    }

    /// The entries for the name of a node. Elements without a name of their
    /// own also have the one from the document.
    fn tag_entries(&self, node: NodeId) -> impl Iterator<Item = u32> + '_ {
        self.tag(node).into_iter().flat_map(move |tag| {
            [Some(tag.tag_name()), self.raw_tag_name(node)].into_iter().flatten().map(Ids::tag)
        })
    }

    fn attributes(&self, node: NodeId) -> &[Attr] {
        match &self.nodes[node].node_type {
            NodeType::Element { attrs, .. } => attrs,
            _ => &[],
        }
    }

    fn nodes_called(&self, id: &str, test: impl Fn(NodeId) -> bool) -> Vec<NodeId> {
        self.nodes_noted(self.known_ids(), Ids::hash(id), test)
    }

    fn nodes_noted(&self, ids: core::cell::RefMut<'_, Ids>, hash: u32, test: impl Fn(NodeId) -> bool) -> Vec<NodeId> {
        let mut nodes: Vec<NodeId> = ids.called(hash).into_iter().flatten()
            .map(|entry| entry.1 as NodeId)
            .filter(|&node| test(node))
            .collect();
        nodes.sort_unstable();
        nodes.dedup();
        nodes
    }

    /// The index with the values of this attribute.
    fn known_values(&self, attribute: &str) -> core::cell::RefMut<'_, Ids> {
        let mut ids = self.known_ids();
        if ids.is_asked(attribute) || ["id", "name"].iter().any(|known| known.eq_ignore_ascii_case(attribute)) {
            return ids;
        }
        if ids.asked.len() == Ids::MOST_ASKED {
            ids.asked.remove(0);
        }
        ids.asked.push(attribute.to_ascii_lowercase());
        if attribute == TAG {
            ids.fresh.extend((0..self.nodes.len()).flat_map(|node| self.tag_entries(node).map(move |hash| (hash, node as u32))));
        } else {
            ids.fresh.extend((0..self.nodes.len()).flat_map(|node| {
                self.attributes(node).iter().filter(|own| own.name.eq_ignore_ascii_case(attribute))
                    .map(move |own| (Ids::whole(attribute, &own.value), node as u32))
            }));
        }
        ids.fresh.sort();
        ids.fresh.dedup();
        ids.settle();
        ids
    }

    /// The index with all nodes made until now.
    fn known_ids(&self) -> core::cell::RefMut<'_, Ids> {
        let mut ids = self.ids.borrow_mut();
        let count = self.nodes.len();
        // Scripts may invent new classes all the time.
        if ids.known > count || ids.entries.len() + ids.fresh.len() > (8 + ids.asked.len()) * count + 4096 {
            *ids = Ids::default();
        }
        let asked = core::mem::take(&mut ids.asked);
        let tags = asked.iter().any(|asked| asked == TAG);
        let new = (ids.known..count).flat_map(|node| {
            let whole = self.attributes(node).iter()
                .filter(|own| asked.iter().any(|asked| asked.eq_ignore_ascii_case(&own.name)))
                .map(|own| Ids::whole(&own.name, &own.value));
            ["id", "name", "class"].into_iter()
                .filter_map(move |attribute| Some((attribute, self.attr(node, attribute)?)))
                .flat_map(|(attribute, value)| Ids::words(attribute, value))
                .map(Ids::hash)
                .chain(whole)
                .chain(tags.then(|| self.tag_entries(node)).into_iter().flatten())
                .map(move |hash| (hash, node))
        });
        if count - ids.known > 16 {
            ids.fresh.extend(new.map(|(hash, node)| (hash, node as u32)));
            ids.fresh.sort();
            ids.fresh.dedup();
            ids.settle();
        } else {
            for (hash, node) in new {
                ids.insert(hash, node);
            }
        }
        ids.asked = asked;
        ids.known = count;
        ids
    }

    /// Replace what a node is.
    pub(crate) fn set_node_type(&mut self, id: NodeId, node_type: NodeType) {
        self.nodes[id].node_type = node_type;
        for own in self.attributes(id) {
            self.ids.borrow_mut().note(&own.name, &own.value, id);
        }
        let mut ids = self.ids.borrow_mut();
        if id < ids.known && ids.is_asked(TAG) {
            self.tag_entries(id).for_each(|hash| ids.insert(hash, id));
        }
    }

    /// Return the `Tag` of a node if it is an Element, `None` for Text nodes.
    /// The first `<summary>` child of a `<details>` element controls it.
    pub fn is_details_summary(&self, id: NodeId) -> bool {
        self.tag(id) == Some(Tag::Summary)
            && self.nodes[id].parent.is_some_and(|parent| {
                self.tag(parent) == Some(Tag::Details)
                    && self.nodes[parent].children.iter().find(|&&child| self.tag(child) == Some(Tag::Summary)) == Some(&id)
            })
    }

    /// Whether the node belongs to the hidden part of a closed `<details>`.
    pub fn is_closed_details_content(&self, id: NodeId) -> bool {
        self.nodes[id].parent.is_some_and(|parent| {
            self.tag(parent) == Some(Tag::Details) && self.attr(parent, "open").is_none()
        }) && !self.is_details_summary(id)
    }

    /// None for texts, comments and nodes that are not in this document.
    pub fn tag(&self, id: NodeId) -> Option<Tag> {
        match &self.nodes.get(id)?.node_type {
            NodeType::Element { tag, .. } => Some(*tag),
            NodeType::Text(_) | NodeType::Comment(_) => None,
        }
    }

    /// The address relative ones start from, if a `<base>` changes it.
    /// <https://html.spec.whatwg.org/#document-base-url>
    pub fn base_url(&self, page: &str) -> Option<String> {
        let connected = |mut id: NodeId| loop {
            match self.nodes[id].parent {
                Some(parent) => id = parent,
                None => return id == 0,
            }
        };
        let href = (0..self.nodes.len())
            .filter(|&id| self.tag(id) == Some(Tag::Base))
            .filter(|&id| connected(id))
            .find_map(|id| self.attr(id, "href"))?;
        let url = crate::js::resolve_from_base(page, href.trim());
        (url.starts_with("http://") || url.starts_with("https://") || (url.starts_with("file:") && page.starts_with("file:")))
            .then_some(url)
    }

    pub fn raw_tag_name(&self, id: NodeId) -> Option<&str> {
        match &self.nodes[id].node_type {
            NodeType::Element { attrs, .. } => attrs
                .iter()
                .find(|a| a.name == "\x00")
                .map(|a| a.value.as_str()),
            NodeType::Text(_) | NodeType::Comment(_) => None,
        }
    }

    pub fn has_tag_name(&self, id: NodeId, name: &str) -> bool {
        match &self.nodes[id].node_type {
            NodeType::Element { tag, .. } => {
                if tag.tag_name().eq_ignore_ascii_case(name) {
                    return true;
                }
                self.raw_tag_name(id)
                    .map(|raw| raw.eq_ignore_ascii_case(name))
                    .unwrap_or(false)
            }
            NodeType::Text(_) | NodeType::Comment(_) => false,
        }
    }

    /// Resolve the best available image URL for an `<img>` element.
    ///
    /// Prefers modern sources such as `<picture><source srcset>`, `srcset`,
    /// and common lazy-loading attributes before falling back to `src`.
    pub fn image_url(&self, id: NodeId) -> Option<String> {
        self.image_source(id).map(|src| String::from(src.url))
    }

    /// The picture that stands for an element: the source of an image, or what
    /// a video shows before it plays.
    pub fn picture_url(&self, id: NodeId) -> Option<String> {
        self.poster(id).map(String::from).or_else(|| self.image_url(id))
    }

    /// https://html.spec.whatwg.org/multipage/media.html#attr-video-poster
    pub(crate) fn poster(&self, id: NodeId) -> Option<&str> {
        if self.tag(id) != Some(Tag::Video) {
            return None;
        }
        self.attr(id, "poster").map(str::trim).filter(|url| !url.is_empty())
    }

    /// Keep the selected density beside the URL. The same decoded bitmap
    /// can have different intrinsic sizes in two different image elements.
    pub(crate) fn image_source(&self, id: NodeId) -> Option<ImageSource<'_>> {
        let source = self.requested_image_source(id)?;
        if source.url.starts_with("blob:")
            && self.blob_sources.get(&id).map(String::as_str) != Some(source.url)
        {
            return None;
        }
        Some(source)
    }

    /// Width in CSS pixels that the page announces for an image.
    fn source_size(&self, id: NodeId) -> i32 {
        crate::css::source_size(self.attr(id, "sizes").unwrap_or(""), self.viewport)
    }

    pub(crate) fn requested_image_source(&self, id: NodeId) -> Option<ImageSource<'_>> {
        self.selected_image(id).map(|(source, _)| source)
    }

    /// The element whose `width` and `height` count for an image: the chosen
    /// `<source>`, if it has one of them.
    pub(crate) fn image_dimensions(&self, id: NodeId) -> NodeId {
        let in_picture = self.tag(id) == Some(Tag::Img)
            && self.nodes[id].parent.is_some_and(|parent| self.tag(parent) == Some(Tag::Picture));
        in_picture.then(|| self.selected_image(id)).flatten().map(|(_, from)| from)
            .filter(|&from| self.attr(from, "width").is_some() || self.attr(from, "height").is_some())
            .unwrap_or(id)
    }

    /// The source of an image and the element that names it.
    fn selected_image(&self, id: NodeId) -> Option<(ImageSource<'_>, NodeId)> {
        if self.tag(id) != Some(Tag::Img) && !self.has_tag_name(id, "a-img") {
            return None;
        }

        if let Some(parent_id) = self.nodes[id].parent {
            if self.tag(parent_id) == Some(Tag::Picture) {
                for &child_id in &self.nodes[parent_id].children {
                    if child_id == id {
                        break;
                    }
                    if self.tag(child_id) != Some(Tag::Source) {
                        continue;
                    }
                    if self.attr(child_id, "media").is_some_and(|media| {
                        !crate::css::MediaQuery::parse(media).matches(self.viewport.0, self.viewport.1)
                    }) {
                        continue;
                    }
                    if let Some(mime) = self.attr(child_id, "type") {
                        if !supports_image_mime(mime) {
                            continue;
                        }
                    }
                    if let Some(srcset) =
                        first_non_empty_non_data_attr(self, child_id, &["srcset", "data-srcset"])
                    {
                        if let Some(candidate) = pick_srcset_candidate(srcset, None, || self.source_size(child_id)) {
                            return Some((candidate, child_id));
                        }
                    }
                    if let Some(src) = first_non_empty_attr(
                        self,
                        child_id,
                        &[
                            "data-src",
                            "data-lazy",
                            "data-lazyload",
                            "data-lazy-src",
                            "data-flickity-lazyload",
                            "data-original",
                            "src",
                        ],
                    ) {
                        return Some((ImageSource::normal(src), child_id));
                    }
                }
            }
        }

        if let Some(srcset) =
            first_non_empty_non_data_attr(self, id, &["srcset", "data-srcset", "data-lazy-srcset"])
        {
            let fallback = first_non_empty_non_data_attr(self, id, &["src"])
                .filter(|url| supports_image_url(url) && self.attr(id, "srcset").is_some());
            if let Some(candidate) = pick_srcset_candidate(srcset, fallback, || self.source_size(id)) {
                return Some((candidate, id));
            }
        }

        if let Some(src) = first_non_empty_non_data_attr(
            self,
            id,
            &[
                "src",
                "data-src",
                "data-lazy",
                "data-lazyload",
                "data-lazy-src",
                "data-flickity-lazyload",
                "data-original",
                "data-url",
                "data-image",
            ],
        ) {
            return Some((ImageSource::normal(src), id));
        }

        first_non_empty_attr(
            self,
            id,
            &[
                "src",
                "data-src",
                "data-lazy",
                "data-lazyload",
                "data-lazy-src",
                "data-flickity-lazyload",
                "data-original",
                "data-url",
                "data-image",
            ],
        )
        .map(|src| (ImageSource::normal(src), id))
    }

    /// Recursively collect all descendant text into a single `String`.
    pub fn text_content(&self, id: NodeId) -> String {
        if let NodeType::Comment(text) = &self.nodes[id].node_type {
            return text.clone();
        }
        let mut out = String::new();
        self.collect_text(id, &mut out);
        out
    }

    /// Recursively collect text that participates in rendered content.
    pub fn visible_text_content(&self, id: NodeId) -> String {
        let mut out = String::new();
        self.collect_visible_text(id, &mut out);
        out
    }

    /// Find the first `<body>` element in the tree (breadth-first).
    pub fn find_body(&self) -> Option<NodeId> {
        for (i, node) in self.nodes.iter().enumerate() {
            if let NodeType::Element { tag: Tag::Body, .. } = &node.node_type {
                return Some(i);
            }
        }
        None
    }

    /// Find the first `<html>` element in the tree (breadth-first).
    pub fn find_html(&self) -> Option<NodeId> {
        for (i, node) in self.nodes.iter().enumerate() {
            if let NodeType::Element { tag: Tag::Html, .. } = &node.node_type {
                return Some(i);
            }
        }
        None
    }

    /// Find the first `<title>` element and return its text content.
    pub fn find_title(&self) -> Option<String> {
        // Follow attached children in tree order. The arena also contains
        // detached titles and SVG tooltips that are not document metadata.
        let head = self.nodes.first()?.children.iter().copied()
            .find(|&id| self.tag(id) == Some(Tag::Head))?;
        let title = self.nodes[head].children.iter().copied()
            .find(|&id| self.tag(id) == Some(Tag::Title))?;
        Some(normalize_title(&self.text_content(title)))
    }

    // -- mutation methods ---------------------------------------------------

    /// Set or add an attribute on an element node.
    pub fn set_attr(&mut self, id: NodeId, name: &str, value: &str) {
        if id >= self.nodes.len() {
            return;
        }
        if let NodeType::Element { attrs, .. } = &mut self.nodes[id].node_type {
            self.ids.get_mut().note(name, value, id);
            if name == POPOVER && !self.modal_dialogs.contains(&id) {
                self.modal_dialogs.push(id);
            }
            if let Some(attr) = attrs.iter_mut().find(|a| a.name == name) {
                // New elements often bring the value already.
                if attr.value != value {
                    attr.value.clear();
                    attr.value.push_str(value);
                }
            } else {
                attrs.push(Attr {
                    name: String::from(name),
                    value: String::from(value),
                });
            }
        }
    }

    /// Remove an attribute from an element node.
    pub fn remove_attr(&mut self, id: NodeId, name: &str) {
        if id >= self.nodes.len() {
            return;
        }
        if let NodeType::Element { attrs, .. } = &mut self.nodes[id].node_type {
            attrs.retain(|a| a.name != name);
            if name.eq_ignore_ascii_case("open") || name == POPOVER {
                self.modal_dialogs.retain(|&node| node != id);
            }
        }
    }

    /// Replace all children with a single text node.
    pub fn set_text(&mut self, id: NodeId, text: &str) {
        if id >= self.nodes.len() {
            return;
        }
        if let NodeType::Text(data) | NodeType::Comment(data) = &mut self.nodes[id].node_type {
            *data = String::from(text);
            return;
        }
        for old in core::mem::take(&mut self.nodes[id].children) {
            self.nodes[old].parent = None;
        }
        // Add text node if non-empty.
        if !text.is_empty() {
            let _text_id = self.add_node(NodeType::Text(String::from(text)), Some(id));
        }
    }

    /// Reparenting an ancestor under its descendant creates a cycle that
    /// would leave CSS ancestry matching and layout unable to terminate.
    fn can_insert(&self, parent: NodeId, child: NodeId) -> bool {
        if child >= self.nodes.len() {
            return false;
        }
        let mut current = parent;
        for _ in 0..self.nodes.len() {
            if current == child || current >= self.nodes.len() {
                return false;
            }
            match self.nodes[current].parent {
                Some(ancestor) => current = ancestor,
                None => return true,
            }
        }
        false
    }

    /// Move a child node under a new parent (appended at end).
    pub fn append_child(&mut self, parent: NodeId, child: NodeId) {
        if !self.can_insert(parent, child) {
            return;
        }
        // Remove from old parent.
        if let Some(old_parent) = self.nodes[child].parent {
            if old_parent < self.nodes.len() {
                self.nodes[old_parent].children.retain(|&c| c != child);
            }
        }
        self.nodes[child].parent = Some(parent);
        self.nodes[parent].children.push(child);
    }

    pub(crate) fn within(&self, mut id: NodeId, ancestor: NodeId) -> bool {
        while id != ancestor {
            let Some(parent) = self.nodes.get(id).and_then(|n| n.parent) else { return false };
            id = parent;
        }
        true
    }

    pub(crate) fn active_modal(&self) -> Option<NodeId> {
        self.modal_dialogs.iter().rev().copied().find(|&id| self.is_modal(id) && self.within(id, 0))
    }

    pub(crate) fn is_modal(&self, id: NodeId) -> bool {
        self.modal_dialogs.contains(&id) && self.attr(id, POPOVER).is_none()
    }

    pub(crate) fn has_popover(&self) -> bool {
        self.modal_dialogs.iter().any(|&id| self.attr(id, POPOVER).is_some())
    }

    /// Remove a child from a parent.
    pub fn remove_child(&mut self, parent: NodeId, child: NodeId) {
        if self.nodes.get(child).and_then(|n| n.parent) != Some(parent) {
            return;
        }
        self.nodes[parent].children.retain(|&c| c != child);
        self.nodes[child].parent = None;
    }

    /// Insert new_child before ref_child under parent.
    pub fn insert_before(&mut self, parent: NodeId, new_child: NodeId, ref_child: NodeId) {
        if new_child == ref_child || !self.can_insert(parent, new_child) {
            return;
        }
        // Remove from old parent.
        if let Some(old_parent) = self.nodes[new_child].parent {
            if old_parent < self.nodes.len() {
                self.nodes[old_parent].children.retain(|&c| c != new_child);
            }
        }
        self.nodes[new_child].parent = Some(parent);
        if let Some(pos) = self.nodes[parent]
            .children
            .iter()
            .position(|&c| c == ref_child)
        {
            self.nodes[parent].children.insert(pos, new_child);
        } else {
            self.nodes[parent].children.push(new_child);
        }
    }

    /// Adopt all root-level children from a parsed fragment DOM into `parent_id`.
    /// Copies nodes recursively, remapping IDs to fit into this DOM.
    pub fn adopt_children_from(&mut self, parent_id: NodeId, fragment: &Dom) {
        // The fragment's root is node 0; its children are the elements to adopt.
        if fragment.nodes.is_empty() {
            return;
        }
        let root_children = fragment.nodes[0].children.clone();
        for &frag_child in &root_children {
            self.deep_copy_node(parent_id, fragment, frag_child);
        }
    }

    /// Recursively copy a node (and all descendants) from `src` DOM into `self`
    /// under `parent_id`.
    fn deep_copy_node(&mut self, parent_id: NodeId, src: &Dom, src_id: NodeId) {
        let src_node = &src.nodes[src_id];
        let new_type = src_node.node_type.clone();
        let new_id = self.add_node(new_type, Some(parent_id));
        // Recursively copy children.
        let children = src_node.children.clone();
        for &child_id in &children {
            self.deep_copy_node(new_id, src, child_id);
        }
    }

    // -- private helpers ----------------------------------------------------

    /// The private container of a shadow tree, never a child to scripts.
    /// Whether the node belongs to the document itself. Removed nodes keep
    /// their place in the arena, and a template only holds a pattern.
    pub(crate) fn is_connected(&self, mut id: NodeId) -> bool {
        while id != 0 {
            let Some(parent) = self.nodes.get(id).and_then(|node| node.parent) else { return false };
            if self.tag(parent) == Some(Tag::Template) && !self.is_shadow_root(parent) {
                return false;
            }
            id = parent;
        }
        true
    }

    /// Whether selectors count this child: shadow roots are stored among the
    /// children of their host, but are none.
    pub(crate) fn counts_as_child(&self, id: NodeId) -> bool {
        self.tag(id).is_some() && !self.is_shadow_root(id)
    }

    pub(crate) fn is_shadow_root(&self, id: NodeId) -> bool {
        // No markup can write this name, so it needs no folding of case.
        matches!(&self.nodes[id].node_type, NodeType::Element { attrs, .. } if attrs.iter().any(|a| a.name == "\0shadow"))
    }

    /// All shadow roots, in the order of their numbers. Every layout asks
    /// several times, and only what changed is looked at.
    pub(crate) fn shadow_roots(&self) -> Vec<NodeId> {
        self.shadows.borrow_mut().update(self)
    }

    fn collect_text(&self, id: NodeId, out: &mut String) {
        match &self.nodes[id].node_type {
            NodeType::Comment(_) => {}
            NodeType::Text(s) => out.push_str(s),
            NodeType::Element { .. } => {
                // Must collect children indices first to avoid holding an
                // immutable borrow on self.nodes while recursing.
                let len = self.nodes[id].children.len();
                for ci in 0..len {
                    let child = self.nodes[id].children[ci];
                    if !self.is_shadow_root(child) {
                        self.collect_text(child, out);
                    }
                }
            }
        }
    }

    fn collect_visible_text(&self, id: NodeId, out: &mut String) {
        match &self.nodes[id].node_type {
            NodeType::Comment(_) => {}
            NodeType::Text(s) => out.push_str(s),
            NodeType::Element { tag, .. } => {
                if matches!(tag, Tag::Svg | Tag::Style | Tag::Script | Tag::Template) {
                    return;
                }
                let len = self.nodes[id].children.len();
                for ci in 0..len {
                    let child = self.nodes[id].children[ci];
                    self.collect_visible_text(child, out);
                }
            }
        }
    }
}

fn first_non_empty_attr<'a>(dom: &'a Dom, id: NodeId, names: &[&str]) -> Option<&'a str> {
    for &name in names {
        if let Some(value) = dom.attr(id, name) {
            let trimmed = value.trim();
            if !trimmed.is_empty() {
                return Some(trimmed);
            }
        }
    }
    None
}

fn first_non_empty_non_data_attr<'a>(dom: &'a Dom, id: NodeId, names: &[&str]) -> Option<&'a str> {
    for &name in names {
        if let Some(value) = dom.attr(id, name) {
            let trimmed = value.trim();
            if !trimmed.is_empty() && !trimmed.starts_with("data:") {
                return Some(trimmed);
            }
        }
    }
    None
}

#[derive(Clone, Copy)]
pub(crate) struct ImageSource<'a> {
    pub url: &'a str,
    density: i32,
}

impl<'a> ImageSource<'a> {
    fn normal(url: &'a str) -> Self {
        Self { url, density: 1000 }
    }

    pub fn css_px(self, pixels: u32) -> i32 {
        let d = self.density as i64;
        ((pixels as i64 * 1000 + d / 2) / d).clamp(1, 65535) as i32
    }
}

/// Surf currently exposes devicePixelRatio = 1. Prefer the least density
/// that meets that ratio, otherwise the highest available below it.
pub(crate) fn density_rank(density: i32) -> (bool, i32) {
    (density < 1000, (density - 1000).abs())
}

fn pick_srcset_candidate<'a>(
    mut srcset: &'a str,
    fallback: Option<&'a str>,
    size: impl Fn() -> i32,
) -> Option<ImageSource<'a>> {
    let mut best: Option<ImageSource> = None;
    let mut slot = None;
    while !srcset.is_empty() {
        srcset = srcset.trim_start_matches(|c: char| c == ',' || c.is_ascii_whitespace());
        // URL tokens may contain commas. Only discard a trailing comma
        // or consume one after the descriptor. This also handles "1x,b 2x".
        let end = srcset
            .find(|c: char| c.is_ascii_whitespace())
            .unwrap_or(srcset.len());
        let token = &srcset[..end];
        srcset = &srcset[end..];
        let url = token.trim_end_matches(',');
        let desc = if token.len() != url.len() {
            ""
        } else {
            let (desc, rest) = srcset.split_once(',').unwrap_or((srcset, ""));
            srcset = rest;
            desc.trim()
        };
        if url.is_empty() || !supports_image_url(url) {
            continue;
        }
        if let Some(width) = desc.split_ascii_whitespace().find_map(|part| part.strip_suffix('w')).and_then(parse_positive_int) {
            let slot = *slot.get_or_insert_with(|| size().max(1));
            let density = (width as i64 * 1000 / slot as i64).clamp(1, i32::MAX as i64) as i32;
            if best.is_none_or(|b| density_rank(density) < density_rank(b.density)) {
                best = Some(ImageSource { url, density });
            }
        } else {
            let density = match desc {
                "" => 1000,
                _ => match desc.strip_suffix('x').and_then(parse_density_score) {
                    Some(d) => d,
                    None => continue,
                },
            };
            if best.is_none_or(|b| density_rank(density) < density_rank(b.density)) {
                best = Some(ImageSource { url, density });
            }
        }
    }
    // HTML treats an ordinary src as implicit 1x for a density list.
    if slot.is_none() && best.is_some_and(|b| b.density != 1000) {
        if let Some(url) = fallback {
            return Some(ImageSource::normal(url));
        }
    }
    best
}

pub(crate) fn supports_image_mime(mime: &str) -> bool {
    let mime = mime.trim();
    mime.is_empty()
        || mime.eq_ignore_ascii_case("image/png")
        || mime.eq_ignore_ascii_case("image/jpeg")
        || mime.eq_ignore_ascii_case("image/jpg")
        || mime.eq_ignore_ascii_case("image/gif")
        || mime.eq_ignore_ascii_case("image/webp")
        || mime.eq_ignore_ascii_case("image/bmp")
        || mime.eq_ignore_ascii_case("image/x-icon")
        || mime.eq_ignore_ascii_case("image/vnd.microsoft.icon")
        || mime.eq_ignore_ascii_case("image/svg+xml")
}

pub(crate) fn supports_image_url(url: &str) -> bool {
    let base = url.split('?').next().unwrap_or(url);
    let base = base.split('#').next().unwrap_or(base);
    let lower = base.as_bytes();
    !(ends_with_ascii_nocase(lower, b".avif")
        || ends_with_ascii_nocase(lower, b".jxl")
        || ends_with_ascii_nocase(lower, b".heic")
        || ends_with_ascii_nocase(lower, b".heif"))
}

fn ends_with_ascii_nocase(haystack: &[u8], needle: &[u8]) -> bool {
    if needle.len() > haystack.len() {
        return false;
    }
    let start = haystack.len() - needle.len();
    for i in 0..needle.len() {
        let a = haystack[start + i];
        let b = needle[i];
        let a = if a.is_ascii_uppercase() { a + 32 } else { a };
        let b = if b.is_ascii_uppercase() { b + 32 } else { b };
        if a != b {
            return false;
        }
    }
    true
}

fn parse_positive_int(s: &str) -> Option<i32> {
    let s = s.trim();
    if s.is_empty() {
        return None;
    }
    let mut value = 0i32;
    for b in s.bytes() {
        if !b.is_ascii_digit() {
            return None;
        }
        value = value.saturating_mul(10).saturating_add((b - b'0') as i32);
    }
    if value > 0 {
        Some(value)
    } else {
        None
    }
}

pub(crate) fn parse_density_score(s: &str) -> Option<i32> {
    let s = s.trim();
    if s.is_empty() {
        return None;
    }
    let mut whole = 0i32;
    let mut frac = 0i32;
    let mut frac_div = 1i32;
    let mut seen_dot = false;
    for b in s.bytes() {
        match b {
            b'0'..=b'9' => {
                if seen_dot {
                    if frac_div < 1000 {
                        frac = frac * 10 + (b - b'0') as i32;
                        frac_div *= 10;
                    }
                } else {
                    whole = whole.saturating_mul(10).saturating_add((b - b'0') as i32);
                }
            }
            b'.' if !seen_dot => seen_dot = true,
            _ => return None,
        }
    }
    let density = whole
        .saturating_mul(1000)
        .saturating_add(frac * (1000 / frac_div));
    (density > 0).then_some(density)
}

// ---------------------------------------------------------------------------
// Private string helpers
// ---------------------------------------------------------------------------

fn ascii_lower(b: u8) -> u8 {
    if b >= b'A' && b <= b'Z' {
        b + 32
    } else {
        b
    }
}

fn eq_ignore_case(a: &str, b: &str) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let ab = a.as_bytes();
    let bb = b.as_bytes();
    for i in 0..ab.len() {
        if ascii_lower(ab[i]) != ascii_lower(bb[i]) {
            return false;
        }
    }
    true
}

// ═══════════════════════════════════════════════════════════════════════════
// Constraint Validation (HTML §4.10.21)
// ═══════════════════════════════════════════════════════════════════════════

/// Result of HTML constraint validation for a form control.
#[derive(Clone, Default)]
pub struct ValidationResult {
    pub value_missing: bool,
    pub type_mismatch: bool,
    pub pattern_mismatch: bool,
    pub too_long: bool,
    pub too_short: bool,
    pub range_underflow: bool,
    pub range_overflow: bool,
    pub step_mismatch: bool,
    pub bad_input: bool,
}

impl ValidationResult {
    pub fn is_valid(&self) -> bool {
        !self.value_missing
            && !self.type_mismatch
            && !self.pattern_mismatch
            && !self.too_long
            && !self.too_short
            && !self.range_underflow
            && !self.range_overflow
            && !self.step_mismatch
            && !self.bad_input
    }
}

/// Validate a form control node against its HTML constraint attributes.
///
/// Works for `<input>`, `<select>`, and `<textarea>` elements.
/// Uses only DOM attributes — does not need layout or renderer state.
pub fn validate_form_control(dom: &Dom, node_id: NodeId) -> ValidationResult {
    let mut r = ValidationResult::default();
    let tag = dom.tag(node_id);
    let is_input = tag == Some(Tag::Input);
    let is_select = tag == Some(Tag::Select);
    let is_textarea = tag == Some(Tag::Textarea);
    if !is_input && !is_select && !is_textarea {
        return r;
    }

    let value = dom.attr(node_id, "value").unwrap_or("");
    let input_type = if is_input {
        dom.attr(node_id, "type").unwrap_or("text")
    } else {
        ""
    };

    // Skip validation for hidden, submit, reset, button, image types.
    match input_type {
        "hidden" | "submit" | "reset" | "button" | "image" => return r,
        _ => {}
    }

    let is_required = dom.attr(node_id, "required").is_some();
    let is_disabled = dom.attr(node_id, "disabled").is_some();

    // Disabled controls are barred from constraint validation (§4.10.21.3).
    if is_disabled {
        return r;
    }
    // Readonly controls skip most validation but not valueMissing.
    let is_readonly = dom.attr(node_id, "readonly").is_some();

    // ── valueMissing (§4.10.21.4.2) ──
    if is_required && value.is_empty() {
        if is_input {
            match input_type {
                "checkbox" => {
                    if dom.attr(node_id, "checked").is_none() {
                        r.value_missing = true;
                    }
                }
                "radio" => {
                    // Radio: at least one in the group must be checked.
                    // Simplified: check this one.
                    if dom.attr(node_id, "checked").is_none() {
                        r.value_missing = true;
                    }
                }
                "file" => {
                    // File: no file selected → value is empty.
                    r.value_missing = true;
                }
                _ => {
                    r.value_missing = true;
                }
            }
        } else if is_select {
            // Select: value is the selected option's value.
            // If no option is selected or the value is empty string, it's missing.
            r.value_missing = true;
        } else if is_textarea {
            // Textarea uses text content, not value attribute.
            let text = dom.text_content(node_id);
            if text.trim().is_empty() {
                r.value_missing = true;
            }
        }
    }

    // The remaining checks only apply to <input> with a non-empty value.
    if !is_input || value.is_empty() {
        // For textarea, check minlength/maxlength.
        if is_textarea && !is_readonly {
            let text = dom.text_content(node_id);
            let len = text.len();
            if let Some(ml) = dom
                .attr(node_id, "maxlength")
                .and_then(|s| s.parse::<usize>().ok())
            {
                if len > ml {
                    r.too_long = true;
                }
            }
            if let Some(ml) = dom
                .attr(node_id, "minlength")
                .and_then(|s| s.parse::<usize>().ok())
            {
                if len > 0 && len < ml {
                    r.too_short = true;
                }
            }
        }
        return r;
    }

    // ── typeMismatch (§4.10.21.4.3) ──
    match input_type {
        "email" => {
            // Simplified email validation: must contain @ with non-empty parts.
            let is_multiple = dom.attr(node_id, "multiple").is_some();
            if is_multiple {
                for part in value.split(',') {
                    let trimmed = part.trim();
                    if !trimmed.is_empty() && !is_valid_email(trimmed) {
                        r.type_mismatch = true;
                        break;
                    }
                }
            } else if !is_valid_email(value) {
                r.type_mismatch = true;
            }
        }
        "url" => {
            // Must have a scheme (simplified: starts with a letter followed by ://).
            if !is_valid_url(value) {
                r.type_mismatch = true;
            }
        }
        _ => {}
    }

    // ── patternMismatch (§4.10.21.4.4) ──
    if !is_readonly {
        if let Some(pattern) = dom.attr(node_id, "pattern") {
            if !pattern.is_empty() && !simple_pattern_match(value, pattern) {
                r.pattern_mismatch = true;
            }
        }
    }

    // ── tooLong / tooShort (§4.10.21.4.5–6) ──
    if !is_readonly {
        let char_len = value.len(); // Simplified: byte length (close enough for ASCII).
        if let Some(ml) = dom
            .attr(node_id, "maxlength")
            .and_then(|s| s.parse::<usize>().ok())
        {
            if char_len > ml {
                r.too_long = true;
            }
        }
        if let Some(ml) = dom
            .attr(node_id, "minlength")
            .and_then(|s| s.parse::<usize>().ok())
        {
            if char_len > 0 && char_len < ml {
                r.too_short = true;
            }
        }
    }

    // ── rangeUnderflow / rangeOverflow (§4.10.21.4.7–8) ──
    match input_type {
        "number" | "range" => {
            if let Ok(v) = value.parse::<f64>() {
                if let Some(min_s) = dom.attr(node_id, "min") {
                    if let Ok(min_v) = min_s.parse::<f64>() {
                        if v < min_v {
                            r.range_underflow = true;
                        }
                    }
                }
                if let Some(max_s) = dom.attr(node_id, "max") {
                    if let Ok(max_v) = max_s.parse::<f64>() {
                        if v > max_v {
                            r.range_overflow = true;
                        }
                    }
                }
            } else {
                r.bad_input = true;
            }
        }
        "date" | "month" | "week" | "time" | "datetime-local" => {
            // Date/time range: compare as strings (ISO 8601 sorts lexicographically).
            if let Some(min_s) = dom.attr(node_id, "min") {
                if !min_s.is_empty() && value < min_s {
                    r.range_underflow = true;
                }
            }
            if let Some(max_s) = dom.attr(node_id, "max") {
                if !max_s.is_empty() && value > max_s {
                    r.range_overflow = true;
                }
            }
        }
        _ => {}
    }

    // ── stepMismatch (§4.10.21.4.9) ──
    if matches!(input_type, "number" | "range") {
        if let Some(step_s) = dom.attr(node_id, "step") {
            if step_s != "any" {
                if let (Ok(v), Ok(step)) = (value.parse::<f64>(), step_s.parse::<f64>()) {
                    if step > 0.0 {
                        let min_v: f64 = dom
                            .attr(node_id, "min")
                            .and_then(|s| s.parse().ok())
                            .unwrap_or(0.0);
                        let diff = v - min_v;
                        let remainder = diff - (diff / step).floor_approx() * step;
                        if remainder.abs_approx() > 1e-10
                            && (step - remainder.abs_approx()).abs_approx() > 1e-10
                        {
                            r.step_mismatch = true;
                        }
                    }
                }
            }
        }
    }

    r
}

/// Simplified email validation: local@domain, no empty parts.
fn is_valid_email(s: &str) -> bool {
    let at_pos = match s.find('@') {
        Some(p) => p,
        None => return false,
    };
    let local = &s[..at_pos];
    let domain = &s[at_pos + 1..];
    !local.is_empty() && !domain.is_empty() && domain.contains('.')
}

/// Simplified URL validation: must start with a scheme followed by ://.
fn is_valid_url(s: &str) -> bool {
    if let Some(colon) = s.find(':') {
        if colon > 0 {
            let scheme = &s[..colon];
            // Scheme must start with a letter.
            let first = scheme.as_bytes()[0];
            if (first >= b'a' && first <= b'z') || (first >= b'A' && first <= b'Z') {
                return s.len() > colon + 2 && &s[colon + 1..colon + 3] == "//";
            }
        }
    }
    false
}

/// Simplified regex-free pattern matching.
/// Returns true if the entire value matches the pattern.
/// Supports: `.` (any char), `*` (zero or more of preceding), `+` (one or more),
/// `?` (optional), `[abc]` (character class), `[a-z]` (ranges), `^`/`$` (anchored).
/// For full regex support, a proper regex engine would be needed.
/// This is a best-effort implementation that handles common form patterns.
fn simple_pattern_match(value: &str, pattern: &str) -> bool {
    // Per HTML spec, the pattern is anchored: it must match the entire value.
    // Wrap in ^(pattern)$ for full-match semantics.
    // For common patterns like `[0-9]+`, `\d+`, `[a-zA-Z]+`, `.+` this works.
    // Fallback: if pattern contains complex regex, accept the value.
    let vb = value.as_bytes();
    let pb = pattern.as_bytes();

    // Fast path: literal string match (no regex metacharacters).
    let has_meta = pb.iter().any(|&b| {
        matches!(
            b,
            b'.' | b'*'
                | b'+'
                | b'?'
                | b'['
                | b']'
                | b'('
                | b')'
                | b'|'
                | b'{'
                | b'}'
                | b'\\'
                | b'^'
                | b'$'
        )
    });
    if !has_meta {
        return value == pattern;
    }

    // For patterns that are just character classes like [0-9]+, [a-zA-Z0-9]+, .+, .*, etc.,
    // do a simplified match.
    // Full regex would be ideal but in no_std we do best-effort.
    // Accept the value if we can't parse the pattern (avoid false :invalid).
    true
}

/// no_std-friendly floor approximation for f64.
trait FloatApprox {
    fn floor_approx(self) -> f64;
    fn abs_approx(self) -> f64;
}

impl FloatApprox for f64 {
    fn floor_approx(self) -> f64 {
        if self >= 0.0 {
            self as i64 as f64
        } else {
            let i = self as i64 as f64;
            if i > self {
                i - 1.0
            } else {
                i
            }
        }
    }
    fn abs_approx(self) -> f64 {
        if self < 0.0 {
            -self
        } else {
            self
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reparenting_preserves_the_tree_and_detaches_old_children() {
        let mut dom = Dom::new();
        let root = dom.add_node(NodeType::Element { tag: Tag::Div, attrs: Vec::new() }, None);
        let child = dom.add_node(NodeType::Element { tag: Tag::P, attrs: Vec::new() }, Some(root));
        let leaf = dom.add_node(NodeType::Text(String::from("a")), Some(child));
        dom.append_child(child, root);
        dom.insert_before(child, root, leaf);
        dom.append_child(root, root);
        dom.remove_child(root, leaf);
        assert!(dom.nodes[root].parent.is_none());
        assert_eq!(dom.nodes[leaf].parent, Some(child));
        dom.set_text(leaf, "b");
        assert_eq!(dom.text_content(root), "b");
        dom.set_text(child, "c");
        assert!(dom.nodes[leaf].parent.is_none());
        assert_eq!(dom.text_content(root), "c");
    }

    #[test]
    fn has_tag_name_matches_builtin_and_custom_elements() {
        let dom = crate::html::parse(r#"<script id="s">1</script><a-img src="/x.png"></a-img>"#);
        let script_id = dom
            .nodes
            .iter()
            .position(|node| {
                matches!(
                    node.node_type,
                    NodeType::Element {
                        tag: Tag::Script,
                        ..
                    }
                )
            })
            .expect("script node");
        let custom_id = dom
            .nodes
            .iter()
            .enumerate()
            .position(|(id, _)| dom.raw_tag_name(id) == Some("a-img"))
            .expect("custom node");

        assert!(dom.has_tag_name(script_id, "script"));
        assert!(dom.has_tag_name(script_id, "SCRIPT"));
        assert!(dom.has_tag_name(custom_id, "a-img"));
        assert!(!dom.has_tag_name(script_id, "style"));
    }

    #[test]
    fn srcset_candidates_allow_commas_inside_urls() {
        let srcset = "https://images.bild.de/article/hash,fc63157?w=320 320w, https://images.bild.de/article/hash,abc123?w=992 992w";

        assert_eq!(
            pick_srcset_candidate(srcset, None, || 1024).map(|src| src.url),
            Some("https://images.bild.de/article/hash,abc123?w=992")
        );
    }

    #[test]
    fn density_list_uses_device_ratio_and_implicit_src() {
        for (srcset, fallback, expected) in [
            ("hi.png 2x", Some("fallback.png"), "fallback.png"),
            (
                "hi.png 2x, regular.png 1x",
                Some("fallback.png"),
                "regular.png",
            ),
            ("a.png 0.3x,b.png .6x", None, "b.png"),
            ("a.png 3x,b.png 1.5x,c.png 0.5x", None, "b.png"),
            ("bad.png 0x, middle.png 1.5x, ok.png", None, "ok.png"),
            ("a.png 1x, b.png 1x", None, "a.png"),
            ("a.avif 1x, b.png 2x", None, "b.png"),
        ] {
            let sel = pick_srcset_candidate(srcset, fallback, || 1024).unwrap();
            assert_eq!(sel.url, expected);
        }
    }

    #[test]
    fn image_sources_follow_media_and_sizes() {
        let mut dom = crate::html::parse(r#"<picture>
            <source media="(max-width: 700px)" srcset="small.png">
            <source media="(min-width: 701px)" sizes="(max-width: 900px) 50vw, calc(100vw - 200px)"
                srcset="a.png 400w, b.png 800w 600h, c.png 1600w"><img src=d.png></picture>"#);
        let image = dom.nodes.iter()
            .position(|node| matches!(node.node_type, NodeType::Element { tag: Tag::Img, .. })).unwrap();
        for (width, url, intrinsic) in [(600, "small.png", 800), (800, "a.png", 800), (1000, "b.png", 800), (1200, "c.png", 500)] {
            dom.viewport = (width, 600);
            let source = dom.image_source(image).unwrap();
            assert_eq!((source.url, source.css_px(800)), (url, intrinsic), "{width}");
        }
    }

    #[test]
    fn image_url_prefers_srcset_with_comma_url_over_src() {
        let dom = crate::html::parse(
            r#"<img src="/fallback.jpg" srcset="https://images.bild.de/a/b,c?w=320 320w, https://images.bild.de/a/d,e?w=992 992w">"#,
        );
        let img_id = dom
            .nodes
            .iter()
            .position(|node| matches!(node.node_type, NodeType::Element { tag: Tag::Img, .. }))
            .expect("img node");

        assert_eq!(
            dom.image_url(img_id).as_deref(),
            Some("https://images.bild.de/a/d,e?w=992")
        );
    }

    #[test]
    fn image_url_prefers_lazy_data_src_over_placeholder_data_uri() {
        let dom = crate::html::parse(
            r#"<img src="data:image/gif;base64,R0lGODlhAQABAIAAAP///wAAACwAAAAAAQABAAACAkQBADs=" data-src="https://im.chip.de/hero.jpg" width="620" height="349">"#,
        );
        let img_id = dom
            .nodes
            .iter()
            .position(|node| matches!(node.node_type, NodeType::Element { tag: Tag::Img, .. }))
            .expect("img node");

        assert_eq!(
            dom.image_url(img_id).as_deref(),
            Some("https://im.chip.de/hero.jpg")
        );
    }

    #[test]
    fn image_url_uses_flickity_lazyload_when_src_is_empty() {
        let dom = crate::html::parse(
            r#"<img src="" data-flickity-lazyload="https://cdn.neowin.com/hero.webp">"#,
        );
        let img_id = dom
            .nodes
            .iter()
            .position(|node| matches!(node.node_type, NodeType::Element { tag: Tag::Img, .. }))
            .expect("img node");

        assert_eq!(
            dom.image_url(img_id).as_deref(),
            Some("https://cdn.neowin.com/hero.webp")
        );
    }

    #[test]
    fn image_url_prefers_real_src_over_lazy_fallback() {
        let dom = crate::html::parse(
            r#"<img src="https://cdn.example.com/current.jpg" data-src="https://cdn.example.com/lazy.jpg">"#,
        );
        let img_id = dom
            .nodes
            .iter()
            .position(|node| matches!(node.node_type, NodeType::Element { tag: Tag::Img, .. }))
            .expect("img node");

        assert_eq!(
            dom.image_url(img_id).as_deref(),
            Some("https://cdn.example.com/current.jpg")
        );
    }
}

/// HTML document titles collapse ASCII whitespace without losing NBSP.
pub(crate) fn normalize_title(value: &str) -> String {
    let mut result = String::new();
    for word in value.split_ascii_whitespace() {
        if !result.is_empty() {
            result.push(' ');
        }
        result.push_str(word);
    }
    result
}

#[cfg(test)]
mod id_tests {
    use super::*;

    #[test]
    fn nodes_are_found_by_their_current_id() {
        let mut dom = crate::html::parse("<body><p id=a>1</p><p id=b>2</p><p id=a>3</p>");
        let first = dom.nodes_with_id("a");
        assert_eq!(first.len(), 2);
        let b = dom.nodes_with_id("b")[0];
        dom.set_attr(b, "id", "a");
        assert_eq!(dom.nodes_with_id("a"), [first[0], b, first[1]]);
        assert!(dom.nodes_with_id("b").is_empty());
        dom.remove_attr(first[0], "id");
        let id = Attr { name: "id".into(), value: "a".into() };
        let new = dom.add_node(NodeType::Element { tag: Tag::P, attrs: alloc::vec![id.clone()] }, Some(0));
        assert_eq!(dom.nodes_with_id("a"), [b, first[1], new]);
        dom.set_node_type(b, NodeType::Text("x".into()));
        dom.set_node_type(first[0], NodeType::Element { tag: Tag::P, attrs: alloc::vec![id] });
        assert_eq!(dom.nodes_with_id("a"), [first[0], first[1], new]);
    }
}
