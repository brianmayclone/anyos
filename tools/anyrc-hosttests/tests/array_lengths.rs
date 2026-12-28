//! Lengths of arrays: what the compiler works out, and that it never guesses.
use anyrc::driver::{compile, CompileOptions, CrateType, EmitKind};
use anyrc::hir_lower::LoweringContext;
use anyrc::intern::Interner;
use anyrc::macros::expand_macros;
use anyrc::parser::Parser;
use anyrc::resolve::Resolver;
use anyrc::typeck::{TyKind, TypeChecker};

/// The length of the only array in `struct Probe`, or the errors.
fn length(source: &str) -> Result<usize, Vec<String>> {
    let mut interner = Interner::new();
    let mut krate = Parser::new(source, &mut interner).parse_crate();
    expand_macros(&mut krate, &mut interner);
    let hir = LoweringContext::new(&mut interner).lower_crate(&krate);
    let resolved = Resolver::new(&mut interner).resolve_crate(&hir);
    let messages = |errors: &[anyrc::diagnostics::Diagnostic]| errors.iter().map(|e| e.message.clone()).collect::<Vec<_>>();
    assert!(resolved.errors.is_empty(), "{:?}", messages(&resolved.errors));
    let checked = TypeChecker::new(&interner, &resolved).check_crate(&hir);
    if !checked.errors.is_empty() {
        return Err(messages(&checked.errors));
    }
    let probe = interner.lookup("Probe").unwrap();
    let (def, _) = checked.type_def_to_name.iter().find(|(_, name)| **name == probe).unwrap();
    match &checked.struct_defs[def][0].1 {
        TyKind::Array(_, len) => Ok(*len),
        other => panic!("no array: {other:?}"),
    }
}

fn of(len: &str) -> Result<usize, Vec<String>> {
    length(&format!("struct Probe {{ a: [u8; {len}] }}"))
}

#[test]
fn expressions() {
    for (text, expected) in [
        ("4 * (3 + 1) - 2", 14),
        ("u8::MAX as usize + 1", 256),
        ("u32::BITS as usize", 32),
        ("300 as u8 as usize", 44),
        ("i8::MIN as u8 as usize", 128),
        ("u128::MAX.ilog10() as usize + 1", 39),
        ("i128::MAX.ilog10() as usize + 2", 40),
        ("u8::MAX.ilog10() as usize + 1", 3),
        ("2usize.pow(10)", 1024),
        ("100usize.div_ceil(64)", 2),
        ("5usize.next_power_of_two()", 8),
        ("(1 << 4) | 1", 17),
        ("if 2 > 1 { 7 } else { 9 }", 7),
        ("\"anyOS\".len()", 5),
        ("core::mem::size_of::<[u32; 3]>()", 12),
    ] {
        assert_eq!(of(text), Ok(expected), "{text}");
    }
}

#[test]
fn unknown_lengths_are_errors() {
    for text in ["2 - 3", "1 / 0", "255u8 as usize - 256", "usize::MAX + 1"] {
        let errors = of(text).expect_err(text);
        assert!(errors[0].contains("length of this array"), "{text}: {errors:?}");
    }
    let computed = "const fn double(n: usize) -> usize { n * 2 }
        struct Probe { a: [u8; double(4)] }";
    assert!(length(computed).is_err());
    let through_const = "const fn double(n: usize) -> usize { n * 2 }
        const N: usize = double(4);
        struct Probe { a: [u8; N] }";
    assert!(length(through_const).is_err());
}

#[test]
fn associated_constants() {
    // As in itoa: from a trait, through macros, and used before they are written.
    let source = r#"
        struct Probe { a: [u8; i128::MAX_STR_LEN] }
        trait Integer { const MAX_STR_LEN: usize; }
        macro_rules! integers { ($Signed:ident, $Unsigned:ident) => {
            impl Integer for $Unsigned { const MAX_STR_LEN: usize = $Unsigned::MAX.ilog10() as usize + 1; }
            impl Integer for $Signed { const MAX_STR_LEN: usize = $Signed::MAX.ilog10() as usize + 2; }
        } }
        integers!(i32, u32);
        integers!(i128, u128);
    "#;
    assert_eq!(length(source), Ok(40));
    assert_eq!(length(&source.replace("i128::MAX_STR_LEN]", "<i32 as Integer>::MAX_STR_LEN]")), Ok(11));
    let own = "struct Probe { a: [u8; Page::SIZE / Self::PARTS] }
        impl Probe { const PARTS: usize = 4; }
        struct Page;
        impl Page { const SIZE: usize = Self::LINE * 8; const LINE: usize = 64; }";
    assert_eq!(length(&own.replace("Self::PARTS", "Probe::PARTS")), Ok(128));
}

#[test]
fn const_parameters_stay_open() {
    let source = "fn first<const N: usize>(a: [u8; N]) -> u8 { a[0] }
        pub fn main() { let b = first::<3>([1u8, 2, 3]); }";
    let opts = CompileOptions {
        input: "probe.rs".into(),
        crate_name: Some("probe".into()),
        crate_type: CrateType::Lib,
        emit: EmitKind::Obj,
        ..Default::default()
    };
    let errors = compile(source, &opts.input, &opts).err();
    assert!(errors.is_none(), "{:?}", errors.map(|e| e.iter().map(|e| e.message.clone()).collect::<Vec<_>>()));
}

#[test]
fn constants_of_types_are_values_too() {
    let source = "trait Size { const LEN: usize; }
        impl Size for i32 { const LEN: usize = 11; }
        pub fn known() -> usize { i32::LEN + <i32 as Size>::LEN + u32::BITS as usize }";
    let opts = CompileOptions {
        input: "probe.rs".into(),
        output: format!("{}/constants_of_types.mir", std::env::temp_dir().display()),
        crate_name: Some("probe".into()),
        crate_type: CrateType::Lib,
        emit: EmitKind::Mir,
        ..Default::default()
    };
    let mir = String::from_utf8(compile(source, &opts.input, &opts).expect("compile")).unwrap();
    assert_eq!(mir.matches("Int(11)").count(), 2, "{mir}");
    assert_eq!(mir.matches("Int(32)").count(), 1, "{mir}");
}
