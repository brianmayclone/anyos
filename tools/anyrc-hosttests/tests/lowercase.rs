//! Unicode lowercase mappings as a method and a function argument.
mod common;

common::runs! {
    lowercase_method = 1, r#"
        #[no_mangle] pub extern "C" fn probe() -> u32 {
            let mut letters = 'İ'.to_lowercase();
            (letters.next() == Some('i') && letters.next() == Some(775u32 as char)
                && letters.next().is_none() && letters.next().is_none()
                && 'Ä'.to_lowercase().next() == Some('ä')
                && 'Σ'.to_lowercase().next() == Some('σ')
                && '中'.to_lowercase().next() == Some('中')) as u32
        }"#;
    lowercase_callback = 1, r#"
        fn apply<F: Fn(char) -> T, T>(c: char, f: F) -> T { f(c) }
        #[no_mangle] pub extern "C" fn probe() -> u32 {
            let mut letters = apply('İ', char::to_lowercase);
            (letters.next() == Some('i') && letters.next() == Some(775u32 as char)
                && letters.next().is_none() && letters.next().is_none()
                && apply('Σ', char::to_lowercase).next() == Some('σ')
                && apply('中', char::to_lowercase).next() == Some('中')) as u32
        }"#;
}

#[test]
fn lowercase_in_separate_crate() {
    use anyrc::driver::{compile, CompileOptions, CrateType, EmitKind, ExternCrateSpec};
    use anyrc::loader::unpack_rlib;
    use std::{fs, process::Command};

    let dir = std::env::temp_dir().join(format!("anyrc-case-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("letters.rlib");
    let source = r#"
        fn apply<F: Fn(char) -> T, T>(c: char, f: F) -> T { f(c) }
        pub fn converted(c: char) -> u64 {
            let mut letters = apply(c, char::to_lowercase);
            let first = letters.next().unwrap() as u64;
            let second = match letters.next() { Some(c) => c as u64, None => 1114112u64 };
            if letters.next().is_some() || letters.next().is_some() { return 0; }
            first | (second << 32)
        }"#;
    let opts = CompileOptions {
        crate_name: Some("letters".into()),
        crate_type: CrateType::Lib,
        emit: EmitKind::Rlib,
        ..Default::default()
    };
    let lib = compile(source, "lib.rs", &opts).unwrap();
    fs::write(&path, &lib).unwrap();
    fs::write(dir.join("letters.o"), unpack_rlib(&lib).unwrap().0).unwrap();
    let caller = CompileOptions {
        crate_name: Some("caller".into()),
        crate_type: CrateType::Lib,
        emit: EmitKind::Obj,
        extern_crates: vec![ExternCrateSpec {
            name: "letters".into(),
            rlib_path: path.display().to_string(),
        }],
        ..Default::default()
    };
    let source = r#"
        #[no_mangle] pub extern "C" fn probe() -> u32 {
            (letters::converted('İ') == (105u64 | (775u64 << 32))
                && letters::converted('Σ') == (963u64 | (1114112u64 << 32))
                && letters::converted('中') == (20013u64 | (1114112u64 << 32))) as u32
        }"#;
    let obj = compile(source, "caller.rs", &caller).unwrap();
    fs::write(dir.join("caller.o"), obj).unwrap();
    fs::write(
        dir.join("main.c"),
        "unsigned probe(void); int main(void) { return probe() != 1; }",
    )
    .unwrap();
    let qualified = Command::new("objcopy")
        .current_dir(&dir)
        .args(["--prefix-symbols=letters::", "letters.o", "qualified.o"])
        .status()
        .unwrap();
    assert!(qualified.success());
    let linked = Command::new("cc")
        .current_dir(&dir)
        .args([
            "-no-pie",
            "main.c",
            "caller.o",
            "qualified.o",
            "-o",
            "check",
        ])
        .output()
        .unwrap();
    assert!(
        linked.status.success(),
        "{}",
        String::from_utf8_lossy(&linked.stderr)
    );
    let status = Command::new(dir.join("check")).status().unwrap();
    fs::remove_dir_all(dir).unwrap();
    assert!(status.success(), "{status}");
}
