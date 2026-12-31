//! XML is read as the standard says, and what is written reads back the same.
use libopc::xml::{decode, Event, Reader, Writer};
use libopc::Error;

const NAMES: &[(&str, &str)] = &[("w", "urn:w"), ("w", "urn:strict-w"), ("r", "urn:r")];

/// The events in one line
fn events(text: &str) -> Result<String, Error> {
    let mut reader = Reader::new(text, NAMES);
    let mut out = String::new();
    while let Some(event) = reader.more()? {
        match event {
            Event::Start(tag) => {
                out += &format!("<{}:{}", tag.key().0, tag.key().1);
                for a in &tag.attrs {
                    out += &format!(" {}:{}={:?}", a.key.0, a.key.1, a.value);
                }
                out += ">";
            }
            Event::End(key) => out += &format!("</{}:{}>", key.0, key.1),
            Event::Text(text) => out += &format!("{text:?}"),
            Event::Eof => unreachable!(),
        }
    }
    Ok(out)
}

#[test]
fn names_do_not_depend_on_the_prefix() {
    let want = Ok("<w:p w:a=\"1\" :b=\"2\"><w:t></w:t></w:p>".into());
    assert_eq!(events(r#"<w:p xmlns:w="urn:w" w:a="1" b="2"><w:t/></w:p>"#), want);
    assert_eq!(events(r#"<p x:a='1' b = "2" xmlns="urn:strict-w" xmlns:x="urn:w"><t></t ></p>"#), want);
    assert_eq!(events(r#"<a xmlns="urn:else"><b xmlns=""/><c xml:space="preserve"/></a>"#).unwrap(),
        "<?:a><:b></:b><?:c xml:space=\"preserve\"></?:c></?:a>");
}

#[test]
fn text_is_resolved() {
    assert_eq!(events("<a b='x&#10;y\nz&quot;'>1 &lt; 2&#x20AC;\r\n<![CDATA[<&>]]><!-- no --></a>\n").unwrap(),
        "<:a :b=\"x\\ny z\\\"\">\"1 < 2€\\n\"\"<&>\"</:a>");
    let utf16: Vec<u8> = "\u{FEFF}<a>ä€😀</a>".encode_utf16().flat_map(u16::to_le_bytes).collect();
    assert_eq!(events(&decode(&utf16).unwrap()).unwrap(), "<:a>\"ä€😀\"</:a>");
    assert_eq!(decode(b"\xEF\xBB\xBF<a/>").unwrap(), "<a/>");
}

#[test]
fn wrong_xml_is_an_error() {
    for text in ["", " ", "x", "<a>", "<a></b>", "<a/><b/>", "<a/>x", "<a b></a>", "<a b=1/>", "<a b='1'c='2'/>", "<a>&b;</a>",
        "<a>&#0;</a>", "<a>&#xD800;</a>", "<a>&#+65;</a>", "<a>& </a>", "<x:a/>", "<a x:b=''/>", "<a", "<a b='", "<!DOCTYPE a", "<a><!--</a>",
        "<a b='<'/>", "</a>", "< a/>", "<![CDATA[x]]><a/>"]
    {
        assert_eq!(events(text), Err(Error::Damaged), "{text}");
    }
    // Entities that grow without end are not followed.
    assert_eq!(events("<!DOCTYPE a [<!ENTITY b \"]>&c;&c;\">]><a>&b;</a>"), Err(Error::Damaged));
    assert_eq!(events(&"<a>".repeat(100_000)), Err(Error::TooLarge));
}

#[test]
fn parts_of_a_file_are_passed_read_and_kept() {
    let text = r#"<w:a xmlns:w="urn:w" xmlns:wps="urn:s" xmlns:no="urn:no"><w:b><w:b/>x</w:b><w:c>1<w:d>2</w:d>3</w:c><w:e Requires="wps"><w:f w:g="&amp;"/></w:e><w:h/></w:a>"#;
    let mut reader = Reader::new(text, NAMES);
    let mut seen = Vec::new();
    while let Some(event) = reader.more().unwrap() {
        let Event::Start(tag) = event else { continue };
        match tag.key().1 {
            "b" => reader.skip().unwrap(),
            "c" => seen.push(reader.text().unwrap()),
            "e" | "h" => seen.push(reader.capture().unwrap()),
            _ => assert_eq!(reader.depth(), 1),
        }
    }
    assert_eq!(seen, ["123",
        r#"<w:e xmlns:wps="urn:s" xmlns:w="urn:w" Requires="wps"><w:f w:g="&amp;"/></w:e>"#,
        r#"<w:h xmlns:w="urn:w"/>"#]);
}

#[test]
fn written_text_reads_back() {
    let odd = "a<b>&\"'\t\n\r\u{1}ü😀]]>";
    let mut out = Writer::new();
    out.start("a");
    out.attr("b", odd);
    out.empty("c", &[("d", "e")]);
    out.text(odd);
    out.raw("<f/>");
    let bytes = out.finish();
    let clean = odd.replace('\u{1}', "");
    assert_eq!(events(&decode(&bytes).unwrap()).unwrap(),
        format!("<:a :b={clean:?}><:c :d=\"e\"></:c>{clean:?}<:f></:f></:a>"));
}

#[test]
fn children_come_one_by_one_however_much_is_read() {
    let text = "<a><b>1</b> <c><d/><d>2</d></c><e/><b>3</b></a>";
    let mut reader = Reader::new(text, NAMES);
    assert_eq!(reader.root().unwrap().raw, "a");
    let mut seen = Vec::new();
    reader
        .children::<Error>(|reader, tag| {
            seen.push(match tag.raw {
                "b" => reader.text()?,
                "c" => {
                    reader.next()?;
                    "c".into()
                }
                raw => raw.into(),
            });
            Ok(())
        })
        .unwrap();
    assert_eq!(seen, ["1", "c", "e", "3"]);
    assert!(matches!(reader.next(), Ok(Event::Eof)));
}
