//! Lists the streams of a file, or writes one to standard output:
//! `cargo run -p libole --example streams -- FILE [STREAM]`
use std::io::Write;

fn main() {
    let mut args = std::env::args().skip(1);
    let bytes = std::fs::read(args.next().expect("name of a file")).unwrap();
    let container = libole::Container::open(bytes).unwrap();
    if let Some(path) = args.next() {
        std::io::stdout().write_all(&container.read(&path).unwrap()).unwrap();
        return;
    }
    for (path, size) in container.streams() {
        assert_eq!(container.read(path).unwrap().len(), size);
        println!("{size:>9} {path:?}");
    }
}
