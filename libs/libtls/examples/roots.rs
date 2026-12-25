//! Writes Mozilla's current list for anyOS: roots DATE FILE. First run
//! `cargo update -p webpki-roots`.
use std::io::Write;

fn main() {
    let args: Vec<_> = std::env::args().collect();
    let date: u32 = args[1].parse().expect("DATE like 20261225");
    let roots = webpki_roots::TLS_SERVER_ROOTS;
    let mut out = b"anyOS roots 1\n".to_vec();
    out.extend(date.to_le_bytes());
    out.extend((roots.len() as u16).to_le_bytes());
    for root in roots {
        let limits = root.name_constraints.as_deref().unwrap_or(&[]);
        for part in [root.subject.as_ref(), root.subject_public_key_info.as_ref(), limits] {
            out.extend((part.len() as u16).to_le_bytes());
            out.extend(part);
        }
    }
    std::fs::File::create(&args[2]).unwrap().write_all(&out).unwrap();
    println!("{} authorities, {} bytes", roots.len(), out.len());
}
