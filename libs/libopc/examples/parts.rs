//! Lists the parts of a file, reads all of them and writes them once more:
//! `cargo run -p libopc --example parts -- FILE [COPY]`
use libopc::{xml, Builder, Limits, Package};

fn main() {
    let mut args = std::env::args().skip(1);
    let file = args.next().expect("name of a file");
    let package = Package::open(std::fs::read(&file).unwrap(), &Limits::default()).unwrap();
    let mimetype = package.mimetype();
    let mut copy = match &mimetype {
        Some(kind) => Builder::odf(kind, package.version().unwrap_or("1.2")),
        None => Builder::opc(),
    };
    for link in package.relationships("").unwrap() {
        copy.relate("", &link.uri, &link.target);
    }
    for name in package.names() {
        let part = package.read(name).unwrap();
        let mut elements = 0;
        if name.ends_with(".xml") || name.ends_with(".rels") {
            let text = xml::decode(&part).unwrap();
            let mut reader = xml::Reader::new(&text, &[]);
            while let Some(event) = reader.more().unwrap() {
                elements += matches!(event, xml::Event::Start(_)) as usize;
            }
        }
        println!("{:>9} {elements:>7} {name}  {}", part.len(), package.content_type(name).unwrap_or("-"));
        let written = name.ends_with(".rels") || matches!(name, "[Content_Types].xml" | "mimetype" | "META-INF/manifest.xml");
        if !written {
            copy.keep(&package, name).unwrap();
        }
    }
    if let Some(target) = args.next() {
        std::fs::write(target, copy.finish().unwrap()).unwrap();
    }
}
