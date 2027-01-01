//! Packages are written, read, taken over and broken.
use libopc::{xml, Builder, Error, Limits, Package};
use libzip::zip::ZipWriter;

const NAMES: &[(&str, &str)] = &[("w", "urn:w"), ("w", "urn:strict-w"), ("r", "urn:r")];

fn sample() -> Vec<u8> {
    let mut b = Builder::opc();
    b.relate("", "officeDocument", "word/document.xml");
    b.relate("", "core-properties", "docProps/core.xml");
    b.add("docProps/core.xml", "application/core", b"<a/>".to_vec());
    b.add("word/document.xml", "application/main", b"<a>one</a>".repeat(1).to_vec());
    assert_eq!(b.relate("word/document.xml", "image", "word/media/a.png"), "rId1");
    assert_eq!(b.relate("word/document.xml", "vbaProject", "word/vba.bin"), "rId2");
    assert_eq!(b.relate_external("word/document.xml", "hyperlink", "https://example.org/?a=1&b=2"), "rId3");
    b.relate("word/vba.bin", "http://schemas.microsoft.com/x/wordVbaData", "word/data.xml");
    b.add("word/media/a.png", "image/png", vec![7; 100]);
    b.add("word/vba.bin", "application/vba", vec![0; 5000]);
    b.add("word/data.xml", "application/data", b"<d/>".to_vec());
    b.finish().unwrap()
}

fn open(bytes: Vec<u8>) -> Package {
    Package::open(bytes, &Limits::default()).unwrap()
}

#[test]
fn office_package_comes_back() {
    let p = open(sample());
    assert_eq!(p.related("", "officeDocument").unwrap().unwrap(), "word/document.xml");
    assert_eq!(p.related("", "core-properties").unwrap().unwrap(), "docProps/core.xml");
    assert_eq!(p.read("/word/document.xml").unwrap(), b"<a>one</a>");
    assert_eq!(p.read("WORD/Document.xml").unwrap(), b"<a>one</a>");
    assert_eq!(p.content_type("word/media/a.png"), Some("image/png"));
    assert_eq!(p.content_type("_rels/.rels"), Some("application/vnd.openxmlformats-package.relationships+xml"));
    let links = p.relationships("word/document.xml").unwrap();
    assert_eq!(links.len(), 3);
    assert_eq!((links[0].kind.as_str(), links[0].target.as_str()), ("image", "word/media/a.png"));
    assert!(links[2].external && links[2].target == "https://example.org/?a=1&b=2");
    assert_eq!(p.read("nothing"), Err(Error::Missing));
}

#[test]
fn kept_parts_bring_what_they_need() {
    let old = open(sample());
    let mut b = Builder::opc();
    b.relate("", "officeDocument", "word/document.xml");
    b.keep(&old, "word/vba.bin").unwrap();
    b.keep(&old, "word/document.xml").unwrap();
    b.add("word/document.xml", "application/main", b"<new/>".to_vec());
    let id = b.relate("word/document.xml", "vbaProject", "word/vba.bin");
    let new = open(b.finish().unwrap());
    assert_eq!(id, "rId1");
    assert_eq!(new.read("word/document.xml").unwrap(), b"<new/>");
    assert_eq!(new.relationships("word/document.xml").unwrap().len(), 1);
    assert_eq!(new.read("word/vba.bin").unwrap(), vec![0; 5000]);
    assert_eq!(new.content_type("word/vba.bin"), Some("application/vba"));
    assert_eq!(new.relationships("word/vba.bin").unwrap(), old.relationships("word/vba.bin").unwrap());
    assert_eq!(new.read("word/data.xml").unwrap(), b"<d/>");
}

#[test]
fn open_document_package_comes_back() {
    let mut b = Builder::odf("application/vnd.oasis.opendocument.text", "1.4");
    b.add("content.xml", "text/xml", b"<c/>".to_vec());
    b.add("Object 1/content.xml", "text/xml", b"<o/>".to_vec());
    let bytes = b.finish().unwrap();
    assert_eq!(&bytes[30..38], b"mimetype");
    assert_eq!(&bytes[38..77], b"application/vnd.oasis.opendocument.text");
    let p = open(bytes);
    assert_eq!(p.mimetype().unwrap(), "application/vnd.oasis.opendocument.text");
    assert_eq!(p.version(), Some("1.4"));
    assert_eq!(p.content_type("/"), Some("application/vnd.oasis.opendocument.text"));
    let mut b = Builder::odf("x", "1.4");
    b.keep_folder(&p, "Object 1/").unwrap();
    assert_eq!(open(b.finish().unwrap()).read("Object 1/content.xml").unwrap(), b"<o/>");
}

#[test]
fn limits_hold_before_unpacking() {
    let small = Limits { part: 1000, ..Limits::default() };
    assert_eq!(Package::open(sample(), &small).err(), Some(Error::TooLarge));
    assert_eq!(Package::open(sample(), &Limits { total: 5000, ..Limits::default() }).err(), Some(Error::TooLarge));
    assert_eq!(Package::open(sample(), &Limits { parts: 3, ..Limits::default() }).err(), Some(Error::TooLarge));
    // A part that is larger than it says
    let mut zip = ZipWriter::new();
    zip.add("bomb", &vec![0; 1 << 20], true);
    let mut bytes = zip.finish();
    let size = (1u32 << 20).to_le_bytes();
    for at in 0..bytes.len() - 4 {
        if bytes[at..at + 4] == size {
            bytes[at..at + 4].copy_from_slice(&9u32.to_le_bytes());
        }
    }
    assert_eq!(open(bytes).read("bomb"), Err(Error::Damaged));
}

#[test]
fn odd_packages_are_refused() {
    let limits = Limits::default();
    assert_eq!(Package::open(vec![], &limits).err(), Some(Error::NotAPackage));
    assert_eq!(Package::open(b"\xD0\xCF\x11\xE0".to_vec(), &limits).err(), Some(Error::NotAPackage));
    let mut zip = ZipWriter::new();
    zip.add("a", b"1", false);
    zip.add("a", b"2", false);
    assert_eq!(Package::open(zip.finish(), &limits).err(), Some(Error::Damaged));
    let mut zip = ZipWriter::new();
    zip.add("META-INF/manifest.xml", br#"<m:manifest xmlns:m="urn:oasis:names:tc:opendocument:xmlns:manifest:1.0">
        <m:file-entry m:full-path="content.xml" m:media-type="text/xml"><m:encryption-data/></m:file-entry></m:manifest>"#, false);
    assert_eq!(Package::open(zip.finish(), &limits).err(), Some(Error::Encrypted));
}

/// Everything a program would do with a file it does not know.
fn read_all(bytes: Vec<u8>) {
    let limits = Limits { part: 1 << 20, total: 4 << 20, parts: 100 };
    let Ok(p) = Package::open(bytes, &limits) else { return };
    let names: Vec<String> = p.names().map(String::from).collect();
    for name in names {
        let _ = p.relationships(&name);
        if let Ok(part) = p.read(&name) {
            walk(&part);
        }
        let mut b = Builder::opc();
        if b.keep(&p, &name).is_ok() {
            b.finish().unwrap();
        }
    }
}

fn walk(bytes: &[u8]) {
    let Ok(text) = xml::decode(bytes) else { return };
    let mut reader = xml::Reader::new(&text, NAMES);
    let mut count = 0;
    while let Ok(Some(event)) = reader.more() {
        count += 1;
        if let (xml::Event::Start(_), 0) = (event, count % 5) {
            if let Ok(alone) = reader.capture() {
                let mut again = xml::Reader::new(&alone, NAMES);
                while again.more().expect("a captured element stands on its own").is_some() {}
            }
        }
    }
}

fn random(state: &mut u64) -> usize {
    *state ^= *state << 13;
    *state ^= *state >> 7;
    *state ^= *state << 17;
    (*state >> 11) as usize
}

#[test]
fn broken_files_never_panic() {
    let whole = sample();
    for end in 0..whole.len() {
        read_all(whole[..end].to_vec());
    }
    let mut state = 0x9E3779B97F4A7C15;
    for _ in 0..20_000 {
        let mut bytes = whole.clone();
        for _ in 0..1 + random(&mut state) % 6 {
            let at = random(&mut state) % bytes.len();
            bytes[at] = random(&mut state) as u8;
        }
        read_all(bytes);
    }
    let text = br#"<?xml version="1.0"?><!DOCTYPE a [<!ENTITY b "c">]><w:a xmlns:w="urn:w" xmlns="urn:q" w:b='1&amp;2'><c/><!-- x --><w:d w:e="f">t&#x41;<![CDATA[<z>]]></w:d><g xmlns:h="urn:r" h:i="">u</g></w:a>"#;
    walk(text);
    const PIECES: &[&[u8]] = &[b"<", b">", b"/", b"&", b"\"", b"xmlns:w=\"\"", b"]]>", b"<!--", b"\xFF", b":", b"=", b"<w:a>", b"</w:a>"];
    for _ in 0..200_000 {
        let mut bytes = text.to_vec();
        for _ in 0..1 + random(&mut state) % 4 {
            let at = random(&mut state) % bytes.len();
            let to = (at + random(&mut state) % 8).min(bytes.len());
            bytes.splice(at..to, PIECES[random(&mut state) % PIECES.len()].iter().copied());
        }
        walk(&bytes);
    }
}

/// What is written can be opened again.
#[test]
fn too_large_parts_are_not_written() {
    let limit = Limits::default().part;
    for (size, fits) in [(limit, true), (limit + 1, false)] {
        let mut to = Builder::odf("text/plain", "1.3");
        to.add("content.xml", "text/xml", vec![b' '; size]);
        match to.finish() {
            Ok(bytes) => assert!(fits && Package::open(bytes, &Limits::default()).is_ok()),
            Err(error) => assert!(!fits && error == Error::TooLarge),
        }
    }
}
