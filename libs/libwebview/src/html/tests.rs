#[test]
fn the_first_of_equal_attributes_counts() {
    let (attrs, closed) = super::parse_attrs(b" a=1 B='2' b=3 a c c=4 />", &mut 0);
    let found: alloc::vec::Vec<_> = attrs
        .iter()
        .map(|(name, value)| (name.as_str(), value.as_str()))
        .collect();
    assert_eq!(
        (found.as_slice(), closed),
        ([("a", "1"), ("b", "2"), ("c", "")].as_slice(), true)
    );
}

#[test]
fn normalize_source_lines_before_decoding_entities() {
    use super::{parse, parse_fragment, Tag};
    for dom in [parse, parse_fragment]
        .map(|read| read("<pre title='a\r\nb\rc'>ä\r\r\n界\rnext\n&#13;</pre>"))
    {
        let pre = (0..dom.nodes.len())
            .find(|&id| dom.tag(id) == Some(Tag::Pre))
            .unwrap();
        assert_eq!(dom.attr(pre, "title"), Some("a\nb\nc"));
        assert_eq!(dom.text_content(pre), "ä\n\n界\nnext\n\r");
    }
}

#[test]
fn comment_offsets_follow_normalized_input() {
    use super::{parse, parse_template_fragment, NodeType, Tag};
    let source = "a\r\n<!--ö\rb-->";
    let dom = parse(source);
    assert!(dom
        .nodes
        .iter()
        .any(|node| matches!(&node.node_type, NodeType::Comment(text) if text == "ö\nb")));
    let mut comments = alloc::collections::BTreeMap::new();
    parse_template_fragment(source, Tag::Div, &mut comments);
    assert_eq!(comments.values().next().unwrap(), "ö\nb");
}

#[test]
fn raw_text_ends_at_every_valid_end_tag() {
    for (source, text, rest) in [
        ("a<b</style\n >x", "a<b", "x"),
        ("ä</styles></STYLE/ y='1'>x", "ä</styles>", "x"),
        ("a</style", "a</style", ""),
        ("a</style ", "a", ""),
        ("a</styl", "a</styl", ""),
        ("</style>", "", ""),
    ] {
        let mut pos = 0;
        assert_eq!(
            super::collect_raw_text(source.as_bytes(), &mut pos, "style"),
            text
        );
        assert_eq!(&source[pos..], rest);
    }
}

#[test]
fn attribute_query_parameters_remain_literal() {
    for (attr, expected) in [
        (
            r#""a.css?x=3&or=w&copy=1&amp;size=6""#,
            "a.css?x=3&or=w&copy=1&size=6",
        ),
        ("'x?b=1&ampersand&note=a&or;'", "x?b=1&ampersand&note=a∨"),
        ("x?foo=1&or=w&lang=en", "x?foo=1&or=w&lang=en"),
        ("'&copy &amp; &#38; &#x26;'", "© & & &"),
        (
            "https://site.test/a/b.js?x=1&y=/ defer",
            "https://site.test/a/b.js?x=1&y=/",
        ),
        ("/z>text", "/z"),
    ] {
        assert_eq!(super::read_attr_value(attr.as_bytes(), &mut 0), expected);
    }
}

#[test]
fn space_before_the_head_is_dropped() {
    use super::{parse, Tag};
    for source in ["\n<!doctype html>\n<html>\n <head>\n<title>a</title></head>\n<body> b</body></html>", " <head></head> <body></body>"] {
        let dom = parse(source);
        assert!(dom.tag(dom.nodes[0].children[0]) == Some(Tag::Head), "{source}");
    }
}
