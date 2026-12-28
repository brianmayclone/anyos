//! A mutable reborrow must preserve the access allowed by its source.
mod common;

common::runs! {
    mutable_local_through_binding = 1, r#"
        use core::mem::MaybeUninit;
        #[no_mangle] pub extern "C" fn probe() -> u32 {
            let mut x = MaybeUninit::<u8>::uninit();
            let p = &mut x;
            p.write(1u8);
            unsafe { *(p as *const MaybeUninit<u8> as *const u8) as u32 }
        }"#;
    raw_pointer_cast_preserves_address = 53, r#"
        #[no_mangle] pub extern "C" fn probe() -> u32 {
            let mut b = [0u8; 4];
            let p = b.as_mut_ptr().cast::<[u8; 4]>();
            unsafe { (*p)[2] = 53u8; }
            b[2] as u32
        }"#;
    mutable_slot = 7, r#"
        use core::mem::MaybeUninit;
        fn store(p: &mut MaybeUninit<u8>) {
            let q = &mut *p;
            q.write(7u8);
        }
        #[no_mangle] pub extern "C" fn probe() -> u32 {
            let mut b = [MaybeUninit::<u8>::uninit(); 2];
            store(&mut b[1]);
            unsafe { *(b.as_ptr() as *const u8).add(1) as u32 }
        }"#;
    mutable_slice = 9, r#"
        fn store(b: &mut [u8]) {
            let q = &mut *b;
            let a: &mut [u8; 2] = q.try_into().unwrap();
            a[1] = 9;
        }
        #[no_mangle] pub extern "C" fn probe() -> u32 {
            let mut b = [1u8, 2u8];
            store(&mut b);
            b[1] as u32
        }"#;
    mutable_binding_holding_shared_reference = 3, r#"
        #[no_mangle] pub extern "C" fn probe() -> u32 {
            let a = 1u8;
            let b = 3u8;
            let mut p = &a;
            let q = &mut p;
            *q = &b;
            *p as u32
        }"#;
}

#[test]
fn shared_reference_cannot_be_reborrowed_as_mutable() {
    use anyrc::driver::{compile, CompileOptions, CrateType, EmitKind};
    let opts = CompileOptions {
        input: "probe.rs".into(),
        crate_name: Some("probe".into()),
        crate_type: CrateType::Lib,
        emit: EmitKind::Obj,
        ..Default::default()
    };
    let invalid = "use core::mem::MaybeUninit; fn f() { let x = MaybeUninit::<u8>::uninit(); let p = &mut x; p.write(1u8); }";
    let errors = compile(invalid, &opts.input, &opts).expect_err("immutable local accepted");
    assert!(errors.iter().any(|e| e.message.contains("cannot write to an immutable binding")));

    for source in [
        "use core::mem::MaybeUninit; fn f(p: &MaybeUninit<u8>) { let q = &mut *p; q.write(7u8); }",
        "fn f(b: &[u8]) { let q = &mut *b; let a: &mut [u8; 2] = q.try_into().unwrap(); }",
        "fn f(b: &[u8]) { let q = &mut (b[0]); *q = 7; }",
    ] {
        let errors = compile(source, &opts.input, &opts).expect_err("invalid reborrow accepted");
        assert!(
            errors.iter().any(|e| e.message.contains("cannot borrow through a shared reference as mutable")),
            "{source}: {:?}",
            errors.iter().map(|e| &e.message).collect::<Vec<_>>()
        );
    }
}

#[test]
fn format_receiver_access_is_distinct_from_borrowing_its_binding() {
    use anyrc::driver::{compile, CompileOptions, CrateType, EmitKind};
    let opts = CompileOptions {
        crate_type: CrateType::Lib,
        emit: EmitKind::Obj,
        ..Default::default()
    };
    for (source, message) in [
        (r#"fn f<W: core::fmt::Write>(dst: &W) { let _ = write!(dst, "x"); }"#,
         "cannot write through a shared reference"),
        (r#"fn f<W: core::fmt::Write>(dst: W) { let _ = writeln!(dst, "x"); }"#,
         "cannot write to an immutable binding"),
        ("fn f<W>(dst: &mut W) { let _ = &mut dst; }",
         "cannot write to an immutable binding"),
    ] {
        let errors = compile(source, "probe.rs", &opts).expect_err("invalid borrow accepted");
        assert!(errors.iter().any(|e| e.message.contains(message)), "{errors:?}");
    }
}
