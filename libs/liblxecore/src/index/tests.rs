use super::PackageLookup;

#[test]
fn borrowed_paragraphs_keep_line_endings_and_exclude_blank_lines() {
    let first = b"Filename: a\r\nPackage: first\r\nArchitecture: all\r\nDescription: \xff\r\n";
    let last = b"Package: last\nArchitecture: amd64\nFilename: b";
    let bytes = [b"\n\r\n".as_slice(), first, b"\r\n\n", last].concat();
    let index = PackageLookup::new("amd64", &bytes);
    for (name, offset, expected) in [
        ("first", 3, first.as_slice()),
        ("last", bytes.len() - last.len(), last.as_slice()),
    ] {
        let record = index.find(name).unwrap();
        assert_eq!(record, expected);
        assert_eq!(record.as_ptr(), bytes[offset..].as_ptr());
    }
}

#[test]
fn rejected_records_and_duplicates_cannot_register_providers() {
    let bytes = b"Provides: wrong\nPackage: a\nArchitecture: arm64\nFilename: x\n\n\
                  Provides: missing\nPackage: a\nArchitecture: all\n\n\
                  Provides: invalid\nPackage: \xff\nArchitecture: all\nFilename: y\n\n\
                  Provides: valid\nPackage: a\nArchitecture: all\nFilename: z\n\n\
                  Provides: duplicate\nPackage: a\nArchitecture: amd64\nFilename: d\n";
    let index = PackageLookup::new("amd64", bytes);
    let record = index.find("a").unwrap();
    assert!(record.ends_with(b"Filename: z\n"));
    assert_eq!(index.find("valid"), Some(record));
    for name in ["wrong", "missing", "invalid", "duplicate"] {
        assert_eq!(index.find(name), None, "{name}");
    }
}

#[test]
fn final_identity_fields_determine_admission() {
    let bytes =
        b"Package: old\nPackage: new \t\nArchitecture: arm64\nArchitecture: all\nFilename: x\n\n\
                  Package: noarch\nArchitecture: all\nArchitecture: arm64\nFilename: y\n\n\
                  Package: empty\nArchitecture: all\nFilename: x\nFilename: \t\r\n\n\
                  Package: bad\nPackage: \xff\nArchitecture: all\nFilename: z";
    let index = PackageLookup::new("amd64", bytes);
    assert!(index.find("new").is_some());
    for name in ["old", "noarch", "empty", "bad"] {
        assert_eq!(index.find(name), None, "{name}");
    }
}

#[test]
fn providers_stop_at_the_next_field_and_skip_invalid_lines() {
    let bytes = b"Package: a\nArchitecture: all\nFilename: x\n\
                  Provides: first:any (= 1), second | third\r\n\
                  \tbad, \xff\r\n fourth\r\nDescription: text\n ignored\nProvides: late";
    let index = PackageLookup::new("amd64", bytes);
    for name in ["first", "second", "third", "fourth"] {
        assert_eq!(index.find(name), Some(bytes.as_slice()), "{name}");
    }
    for name in ["first:any", "bad", "ignored", "late"] {
        assert_eq!(index.find(name), None, "{name}");
    }
}
