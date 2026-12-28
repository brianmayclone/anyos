//! Shows which documents a macOS program opens: `opens Info.plist...`
fn main() {
    for path in std::env::args().skip(1) {
        let data = std::fs::read(&path).expect("cannot read the file");
        let opens = libdmg::plist::parse(&data).map(|info| libmxecore::documents::opens(&info));
        println!("{path}: {}", opens.as_deref().unwrap_or("no property list"));
    }
}
