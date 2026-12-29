//! Generate anyrc's Unicode lowercase mappings in scalar order. No data files
//! are needed on the target. Adjacent pairs often alternate upper and lower.
use std::{env, fmt::Write, fs, path::PathBuf};

fn main() {
    assert_eq!(
        char::UNICODE_VERSION,
        (17, 0, 0),
        "review Unicode mappings after a toolchain update"
    );
    let (major, minor, patch) = char::UNICODE_VERSION;
    let mut source = format!("// Unicode {major}.{minor}.{patch}\nfn to_lowercase(self) -> ToLowercase {{\n    let c = self as u32;\n");
    let mut changes = Vec::new();
    for ch in char::MIN..=char::MAX {
        let mut lower = ch.to_lowercase();
        let first = lower.next().unwrap();
        if let Some(second) = lower.next() {
            assert!(lower.next().is_none(), "extend ToLowercase for {ch:?}");
            writeln!(
                source,
                "    if c == {} {{ return ToLowercase {{ first: {}, second: {} }}; }}",
                ch as u32, first as u32, second as u32
            )
            .unwrap();
        } else if ch != first {
            changes.push((ch as u32, first as i32 - ch as i32));
        }
    }
    source.push_str("    let first = match c {\n");
    let mut i = 0;
    while i < changes.len() {
        let (start, delta) = changes[i];
        let mut end = start;
        let step = changes.get(i + 1).map(|p| p.0 - start).unwrap_or(1);
        i += 1;
        while step <= 2 && changes.get(i) == Some(&(end + step, delta)) {
            end += step;
            i += 1;
        }
        if start == end {
            writeln!(source, "        {start} => {},", start as i32 + delta).unwrap();
        } else {
            let guard = if step == 2 {
                format!(" if (c & 1) == {}", start & 1)
            } else {
                String::new()
            };
            let op = if delta < 0 { '-' } else { '+' };
            writeln!(
                source,
                "        {start}..={end}{guard} => c {op} {},",
                delta.abs()
            )
            .unwrap();
        }
    }
    source.push_str("        _ => c,\n    };\n    ToLowercase { first, second: 1114112 }\n}\n");
    fs::write(
        PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("lowercase.rs"),
        source,
    )
    .unwrap();
}
