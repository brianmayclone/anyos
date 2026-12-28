use anyrc::driver::{compile, CompileOptions, CrateType, EmitKind};
use anyrc::linker::elf;

fn build(source: &str, emit: EmitKind) -> Vec<u8> {
    let opts = CompileOptions {
        input: "probe.rs".into(),
        crate_name: Some("probe".into()),
        crate_type: CrateType::Bin,
        emit,
        ..Default::default()
    };
    compile(source, &opts.input, &opts).expect("compile probe")
}

#[test]
fn imported_and_qualified_uninit_link() {
    let source = r#"
        use core::mem::MaybeUninit;
        fn main() {
            let bytes = [MaybeUninit::<u8>::uninit(); 5];
            let words = core::mem::MaybeUninit::<[u32; 4]>::uninit();
        }
    "#;
    let names = elf::parse_symbol_names(&build(source, EmitKind::Obj));
    assert!(
        !names.iter().any(|name| name.ends_with("::uninit")),
        "{names:?}"
    );
    assert!(!build(source, EmitKind::Exe).is_empty());
}

#[test]
fn unrelated_uninit_still_calls_user_code() {
    let source = r#"
        struct Other;
        impl Other { fn uninit() -> u8 { 37 } }
        fn main() { let n = Other::uninit(); }
    "#;
    let object = elf::parse_object(&build(source, EmitKind::Obj)).unwrap();
    assert!(object
        .relocations
        .iter()
        .any(|reloc| object.symbols[reloc.symbol].name.contains("uninit")));
}
