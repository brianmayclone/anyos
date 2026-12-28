//! Test layout information at the boundary between two separately compiled crates.
//! The caller needs storage for private fields without seeing their names.
use anyrc::driver::{compile, CompileOptions, CrateType, EmitKind, ExternCrateSpec};
use anyrc::loader::{pack_rlib, unpack_rlib};

#[test]
fn private_field_storage_survives_import() {
    let dir = std::env::temp_dir().join(format!("anyrc-storage-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("storage.rlib");
    let source = "pub struct Storage { bytes: [u8; 40] }
        pub fn discard(s: Storage) {}
        impl Storage { pub fn new() -> Storage { Storage { bytes: [7u8; 40] } } }";
    let opts = CompileOptions {
        crate_name: Some("storage".into()),
        crate_type: CrateType::Lib,
        emit: EmitKind::Rlib,
        ..Default::default()
    };
    let lib = compile(source, "lib.rs", &opts).unwrap();
    let (obj, mut meta) = unpack_rlib(&lib).unwrap();
    assert!(!meta.interface_source.contains("bytes"));
    assert_eq!(meta.interface.private_layouts[0].slots, [(0, 40)]);
    let caller = CompileOptions {
        crate_name: Some("caller".into()),
        crate_type: CrateType::Lib,
        emit: EmitKind::Obj,
        extern_crates: vec![ExternCrateSpec {
            name: "storage".into(),
            rlib_path: path.display().to_string(),
        }],
        ..Default::default()
    };
    std::fs::write(&path, &lib).unwrap();
    let probe = "pub fn make() -> storage::Storage { storage::Storage::new() }";
    let object = compile(probe, "caller.rs", &caller).unwrap();
    // x86-64 System V: lea displacement(%rbp), %rdi before the constructor.
    assert!(object
        .windows(3)
        .any(|w| w == [0x48, 0x8d, 0x7d] || w == [0x48, 0x8d, 0xbd]));
    let errors = compile(
        "fn f(s: storage::Storage) { let x = s.bytes; }",
        "caller.rs",
        &caller,
    )
    .unwrap_err();
    assert!(errors.iter().any(|e| e.message.contains("no such field")));
    let mut broken = lib.clone();
    broken.pop();
    assert!(unpack_rlib(&broken).is_none());
    let mut old = pack_rlib(&obj, &meta);
    let offset = old.windows(4).rposition(|w| w == b"ARCL").unwrap();
    old[offset + 4] = 99;
    assert!(unpack_rlib(&old).is_none());
    old.truncate(offset);
    assert!(unpack_rlib(&old).is_some());
    std::fs::write(&path, old).unwrap();
    compile("pub fn unrelated() -> u8 { 1 }", "caller.rs", &caller).unwrap();
    let errors = compile(probe, "caller.rs", &caller).unwrap_err();
    assert!(errors
        .iter()
        .any(|e| e.message.contains("rebuild dependency")));
    meta.interface.private_layouts[0].slots[0].1 = 0;
    assert!(unpack_rlib(&pack_rlib(&obj, &meta)).is_none());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn tuple_fields_need_their_original_positions() {
    let path = std::env::temp_dir().join(format!("anyrc-tuple-{}.rlib", std::process::id()));
    let opts = CompileOptions {
        crate_name: Some("pair".into()),
        crate_type: CrateType::Lib,
        emit: EmitKind::Rlib,
        ..Default::default()
    };
    let lib = compile("pub struct Pair([u8; 40], pub u8);", "lib.rs", &opts).unwrap();
    let (_, meta) = unpack_rlib(&lib).unwrap();
    assert_eq!(meta.interface.private_layouts[0].slots, [(0, 40)]);
    let caller = CompileOptions {
        crate_name: Some("caller".into()),
        crate_type: CrateType::Lib,
        emit: EmitKind::Obj,
        extern_crates: vec![ExternCrateSpec {
            name: "pair".into(),
            rlib_path: path.display().to_string(),
        }],
        ..Default::default()
    };
    let probe = "pub fn get(p: &pair::Pair) -> u8 { p.1 }";
    std::fs::write(&path, &lib).unwrap();
    compile(probe, "caller.rs", &caller).unwrap();
    assert!(compile(
        "fn f(p: &pair::Pair) { let x = p.0; }",
        "caller.rs",
        &caller
    )
    .is_err());
    let offset = lib.windows(4).rposition(|w| w == b"ARCL").unwrap();
    std::fs::write(&path, &lib[..offset]).unwrap();
    let errors = compile(probe, "caller.rs", &caller).unwrap_err();
    assert!(errors
        .iter()
        .any(|e| e.message.contains("rebuild dependency")));
    std::fs::remove_file(path).unwrap();
}
