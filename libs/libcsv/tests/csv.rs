use libcsv::{decode, encode, Charset, Dialect, Reader, Writer};

fn rows(text: &str, dialect: Dialect) -> Vec<Vec<String>> {
    let mut reader = Reader::new(text, dialect);
    let (mut row, mut out) = (Vec::new(), Vec::new());
    while reader.next_row(&mut row) {
        out.push(row.iter().map(|field| field.text.to_string()).collect());
    }
    out
}

fn separator(text: &str) -> char {
    Dialect::detect(text).separator
}

#[test]
fn quotes_lines_and_empty_fields() {
    let text = "a,\"b,1\",\"say \"\"hi\"\"\"\r\n\"two\nlines\",,\n\nlast,";
    assert_eq!(
        rows(text, Dialect::COMMA),
        [vec!["a", "b,1", "say \"hi\""], vec!["two\nlines", "", ""], vec![""], vec!["last", ""]]
    );
}

#[test]
fn a_line_end_at_the_end_is_not_a_row() {
    for text in ["a;b\r\n", "a;b\n", "a;b\r", "a;b"] {
        assert_eq!(rows(text, Dialect::SEMICOLON), [["a", "b"]], "{text:?}");
    }
    assert!(rows("", Dialect::COMMA).is_empty());
}

#[test]
fn odd_quotes_are_kept() {
    assert_eq!(rows("5\" pipe,\"a\"b,\"\"", Dialect::COMMA), [["5\" pipe", "ab", ""]]);
    let mut reader = Reader::new("a,\"open\nb,c", Dialect::COMMA);
    let mut row = Vec::new();
    assert!(reader.next_row(&mut row));
    assert_eq!(row[1].text, "open\nb,c");
    assert!(reader.is_cut_off() && !reader.next_row(&mut row));
}

#[test]
fn finds_the_separator() {
    assert_eq!(separator("Name;Preis\nApfel;1,50\nBirne;2,25\n"), ';');
    assert_eq!(separator("1,5;2,5\n3,5;4,5\n"), ';');
    assert_eq!(separator("name,price\napple,1.50\n\"pear; green\",2\n"), ',');
    assert_eq!(separator("a\tb,c\n1\t2\n"), '\t');
    assert_eq!(separator("a|b\nc|d\n"), '|');
    assert_eq!(separator("one column\nonly\n"), ',');
    assert_eq!(separator(""), ',');
    // A title above the table does not hide it.
    assert_eq!(separator("Report, January\n\na;b;c\n1;2;3\n4;5;6\n"), ';');
}

#[test]
fn the_line_of_excel_decides_and_is_skipped() {
    let text = "sep=|\r\na|b;c\r\n";
    assert_eq!(separator(text), '|');
    assert_eq!(rows(text, Dialect::detect(text)), [["a", "b;c"]]);
}

#[test]
fn finds_the_character_set() {
    let text = "Größe;Preis\r\nÄpfel;5 €\r\n";
    for charset in [Charset::Utf8, Charset::Utf8Mark, Charset::Utf16Le, Charset::Utf16Be, Charset::Windows1252] {
        let encoded = encode(text, charset);
        let decoded = decode(&encoded.bytes, None);
        assert_eq!((decoded.charset, &*decoded.text), (charset, text));
        assert_eq!((encoded.replaced, decoded.replaced), (0, 0));
    }
    let bare = &encode(text, Charset::Utf16Le).bytes[2..];
    assert_eq!(decode(bare, None).text, text);
}

#[test]
fn says_what_a_character_set_cannot_hold() {
    let encoded = encode("Łódź", Charset::Windows1252);
    assert_eq!((encoded.bytes.as_slice(), encoded.replaced), (&b"?\xF3d?"[..], 2));
    assert_eq!(decode(b"a\xFFb", Some(Charset::Utf8)).replaced, 1);
}

#[test]
fn what_is_written_is_read_again() {
    let table = [
        vec!["sep=x", "a;b", " space "],
        vec!["\"", "line\r\nend", ""],
        vec!["", "", ""],
        vec!["=1+1", "007", "ü"],
    ];
    for dialect in [Dialect::COMMA, Dialect::SEMICOLON, Dialect::TAB] {
        let mut writer = Writer::new(dialect);
        for row in &table {
            row.iter().for_each(|field| writer.field(field));
            writer.end_row();
        }
        assert_eq!(rows(&writer.finish(), dialect), table);
    }
}

/// Any bytes give rows, and the reader always moves on.
#[test]
fn damaged_files_end() {
    let letters = b"\"\";,\t\r\nab\xC3\xBC\xFF\x00= ";
    let mut seed = 7u32;
    for length in 0..3000 {
        let bytes: Vec<u8> = (0..length % 97)
            .map(|_| {
                seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
                letters[(seed >> 16) as usize % letters.len()]
            })
            .collect();
        let decoded = decode(&bytes, None);
        let dialect = Dialect::detect(&decoded.text);
        assert!(rows(&decoded.text, dialect).len() <= decoded.text.len());
    }
}
