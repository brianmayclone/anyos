//! A function using a trait method needs a concrete implementation when
//! called by a different crate. Check both the export and the caller's target.
use anyrc::driver::{compile, CompileOptions, CrateType, EmitKind, ExternCrateSpec};
use anyrc::loader::unpack_rlib;

#[test]
fn imported_method_uses_concrete_implementation() {
    let path = std::env::temp_dir().join(format!("anyrc-method-{}.rlib", std::process::id()));
    let source = r#"
        pub trait Counter { fn count(self) -> u32; }
        impl Counter for u32 { fn count(self) -> u32 { self + 1 } }
        impl Counter for u8 { fn count(self) -> u32 { self as u32 + 2 } }
        pub struct Reader;
        impl Reader { pub fn read<T: Counter>(&self, x: T) -> u32 { x.count() } }
    "#;
    let opts = CompileOptions {
        crate_name: Some("counts".into()),
        crate_type: CrateType::Lib,
        emit: EmitKind::Rlib,
        ..Default::default()
    };
    let lib = compile(source, "lib.rs", &opts).unwrap();
    let (_, meta) = unpack_rlib(&lib).unwrap();
    let caller = CompileOptions {
        crate_name: Some("caller".into()),
        crate_type: CrateType::Lib,
        emit: EmitKind::Mir,
        extern_crates: vec![ExternCrateSpec {
            name: "counts".into(),
            rlib_path: path.display().to_string(),
        }],
        ..Default::default()
    };
    std::fs::write(&path, &lib).unwrap();
    for ty in ["u8", "u32"] {
        let symbol = format!("Reader::read$instance${ty}");
        assert!(meta.exports.iter().any(|e| e.name == symbol), "{symbol}");
        let probe = format!("pub fn f(r: &counts::Reader) -> u32 {{ r.read(7{ty}) }}");
        let mir = String::from_utf8(compile(&probe, "caller.rs", &caller).unwrap()).unwrap();
        assert!(mir.contains(&format!("counts::{symbol}")), "{mir}");
    }
    std::fs::remove_file(path).unwrap();
}
