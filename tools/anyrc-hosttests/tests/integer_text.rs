//! The parts of the library itoa, one by one and then together.
mod common;

common::runs! {
    unsigned_abs = 12345, r#"#[no_mangle] pub extern "C" fn probe() -> u32 { let n: i32 = -12345; n.unsigned_abs() }"#;
    logarithm = 9, r#"#[no_mangle] pub extern "C" fn probe() -> u32 { u32::MAX.ilog10() }"#;
    logarithm_in_constant = 11, r#"
        trait Size { const LEN: usize; }
        impl Size for i32 { const LEN: usize = i32::MAX.ilog10() as usize + 2; }
        #[no_mangle] pub extern "C" fn probe() -> u32 { <i32 as Size>::LEN as u32 }"#;
    table_of_text = 49, r#"
        struct Pairs([u8; 4]);
        static PAIRS: Pairs = Pairs(*b"0102");
        #[no_mangle] pub extern "C" fn probe() -> u32 { let i = 1usize; unsafe { *PAIRS.0.get_unchecked(i) as u32 } }"#;
    write_unchecked = 45, r#"
        use core::mem::MaybeUninit;
        #[no_mangle] pub extern "C" fn probe() -> u32 {
            let mut b = [MaybeUninit::<u8>::uninit(); 8];
            let buf = &mut b; let at = 3usize;
            unsafe { buf.get_unchecked_mut(at).write(b'-'); *(buf.as_ptr() as *const u8).add(3) as u32 }
        }"#;
    length_of_array_reference = 11, r#"
        fn len(buf: &mut [u8; 11]) -> u32 { buf.len() as u32 }
        #[no_mangle] pub extern "C" fn probe() -> u32 { let mut b = [0u8; 11]; len(&mut b) }"#;
    associated_type_length = 10, r#"
        trait Text { type Buffer: 'static; fn len(self, b: &mut Self::Buffer) -> u32; }
        impl Text for u32 { type Buffer = [u8; 10]; fn len(self, b: &mut Self::Buffer) -> u32 { b.len() as u32 } }
        #[no_mangle] pub extern "C" fn probe() -> u32 { let mut b = [0u8; 10]; 5u32.len(&mut b) }"#;
    cast_to_associated_type = 10, r#"
        trait Text { type Buffer: 'static; fn len(self, b: &mut Self::Buffer) -> u32; }
        impl Text for u32 { type Buffer = [u8; 10]; fn len(self, b: &mut Self::Buffer) -> u32 { b.len() as u32 } }
        fn of<I: Text>(b: &mut [u8; 40], i: I) -> u32 { let p = b.as_mut_ptr().cast::<I::Buffer>(); i.len(unsafe { &mut *p }) }
        #[no_mangle] pub extern "C" fn probe() -> u32 { let mut b = [0u8; 40]; of(&mut b, 5u32) }"#;
    try_into_number = 1000, r#"#[no_mangle] pub extern "C" fn probe() -> u32 { let a: u32 = 1000.try_into().expect("fits"); a }"#;
    try_into_array = 10, r#"
        fn len(b: &mut [u8; 10]) -> u32 { b[0] = 7; b.len() as u32 }
        #[no_mangle] pub extern "C" fn probe() -> u32 { let mut b = [0u8; 11]; let at = 1usize; len((&mut b[at..]).try_into().unwrap()) }"#;
    part_unchecked = 5, r#"
        #[no_mangle] pub extern "C" fn probe() -> u32 { let b = [0u8; 11]; let s: &[u8] = &b; let w = unsafe { s.get_unchecked(6..) }; w.len() as u32 }"#;
    part_as_text = 6, r#"
        use core::mem::MaybeUninit;
        unsafe fn text(buf: &[MaybeUninit<u8>], offset: usize) -> &str {
            let written = unsafe { buf.get_unchecked(offset..) };
            unsafe { core::str::from_utf8_unchecked(&*(written as *const [MaybeUninit<u8>] as *const [u8])) }
        }
        #[no_mangle] pub extern "C" fn probe() -> u32 { let b = [MaybeUninit::<u8>::uninit(); 11]; unsafe { text(&b, 5).len() as u32 } }"#;
    tuple_result = 2345, r#"
        fn split(v: u32) -> (u32, u32) { let d = (v * 5243) >> 19; (d, v - d * 100) }
        #[no_mangle] pub extern "C" fn probe() -> u32 { let (a, b) = split(2345); a * 100 + b }"#;
    size_of_self = 4, r#"
        trait Wide { fn wide(self) -> u32; }
        impl Wide for u32 { fn wide(self) -> u32 { core::mem::size_of::<Self>() as u32 } }
        #[no_mangle] pub extern "C" fn probe() -> u32 { 1u32.wide() }"#;
    wrong_slice_length = 1, r#"
        #[no_mangle] pub extern "C" fn probe() -> u32 {
            let mut b = [0u8; 11];
            let r: Result<&mut [u8; 10], ()> = (&mut b[2..]).try_into();
            match r { Ok(_) => 0, Err(_) => 1 }
        }"#;
    write_returns_slot = 51, r#"
        use core::mem::MaybeUninit;
        #[no_mangle] pub extern "C" fn probe() -> u32 {
            let mut buf = [MaybeUninit::<u8>::uninit(); 3];
            let slot = buf[1].write(45u8);
            if *slot != 45u8 { return 0; }
            *slot = 51u8;
            unsafe { *(buf.as_ptr() as *const u8).add(1) as u32 }
        }"#;
    write_through_parentheses = 7, r#"
        use core::mem::MaybeUninit;
        fn store(p: &mut MaybeUninit<u8>) { (*p).write(7u8); }
        #[no_mangle] pub extern "C" fn probe() -> u32 {
            let mut slot = MaybeUninit::<u8>::uninit();
            slot.write(1u8);
            store(&mut slot);
            unsafe { *(&slot as *const MaybeUninit<u8> as *const u8) as u32 }
        }"#;
    grouped_byte_table = 57, r#"
        static D: [u8; 10] = (*b"0123456789");
        #[no_mangle] pub extern "C" fn probe() -> u32 { D[9] as u32 }"#;
    grouped_table_constructor = 57, r#"
        struct D([u8; 10]);
        static T: D = (D)(*b"0123456789");
        #[no_mangle] pub extern "C" fn probe() -> u32 { T.0[9] as u32 }"#;
    shared_array_ref = 9, r#"
        fn last(a: &[u8; 2]) -> u32 { a[1] as u32 }
        #[no_mangle] pub extern "C" fn probe() -> u32 {
            let b = [1u8, 2u8, 9u8];
            last((&b[1..]).try_into().unwrap())
        }"#;
    mutable_array_to_shared_slice = 11, r#"
        fn length(s: &[u8]) -> u32 { s.len() as u32 }
        fn forward(a: &mut [u8; 11]) -> u32 { length(a) }
        #[no_mangle] pub extern "C" fn probe() -> u32 {
            let mut a = [0u8; 11];
            forward(&mut a)
        }"#;
    inherited_buffer_write = 53, r#"
        use core::mem::MaybeUninit;
        trait Base { type Buffer; }
        trait Writer: Base { fn put(self, b: &mut Self::Buffer); }
        impl Base for u32 { type Buffer = [MaybeUninit<u8>; 4]; }
        impl Writer for u32 {
            fn put(self, b: &mut Self::Buffer) {
                unsafe { b.get_unchecked_mut(2).write(self as u8); }
            }
        }
        #[no_mangle] pub extern "C" fn probe() -> u32 {
            let mut a = [MaybeUninit::<u8>::uninit(); 4];
            53u32.put(&mut a);
            unsafe { *(a.as_ptr() as *const u8).add(2) as u32 }
        }"#;
    signed_decimal_text = 6, r#"
        use core::mem::MaybeUninit;
        struct Digits([u8; 10]);
        static DIGITS: Digits = Digits(*b"01234\
            56789");
        fn digits(mut n: u32, buf: &mut [MaybeUninit<u8>; 10]) -> usize {
            let mut i = buf.len();
            loop {
                i -= 1;
                unsafe { buf.get_unchecked_mut(i).write(*DIGITS.0.get_unchecked((n % 10) as usize)); }
                n /= 10;
                if n == 0 { break; }
            }
            i
        }
        fn format(n: i32, buf: &mut [MaybeUninit<u8>; 11]) -> &str {
            let mut i = 1 + digits(n.unsigned_abs(), (&mut buf[1..]).try_into().unwrap());
            if n < 0 {
                i -= 1;
                unsafe { buf.get_unchecked_mut(i).write(b'-'); }
            }
            let tail = unsafe { buf.get_unchecked(i..) };
            unsafe { core::str::from_utf8_unchecked(&*(tail as *const [MaybeUninit<u8>] as *const [u8])) }
        }
        fn check(n: i32, expected: &[u8]) -> u32 {
            let mut buf = [MaybeUninit::<u8>::uninit(); 11];
            let text = format(n, &mut buf);
            if text.len() != expected.len() { return 0; }
            let bytes = text.as_bytes();
            let mut i = 0usize;
            while i < expected.len() {
                if bytes[i] != expected[i] { return 0; }
                i += 1;
            }
            text.len() as u32
        }
        #[no_mangle] pub extern "C" fn probe() -> u32 {
            if check(0, b"0") != 1 { return 0; }
            if check(i32::MIN, b"-2147483648") != 11 { return 0; }
            check(-12345, b"-12345")
        }"#;
}

fn rejected(source: &str, message: &str) {
    use anyrc::driver::{compile, CompileOptions, CrateType, EmitKind};
    let opts = CompileOptions {
        input: "probe.rs".into(),
        crate_name: Some("probe".into()),
        crate_type: CrateType::Lib,
        emit: EmitKind::Obj,
        ..Default::default()
    };
    let errors = compile(source, &opts.input, &opts).expect_err("invalid code was accepted");
    let messages: Vec<_> = errors.iter().map(|error| error.message.as_str()).collect();
    assert!(messages.iter().any(|text| text.contains(message)), "{source}: {messages:?}");
}

#[test]
fn shared_storage_cannot_be_written() {
    for body in [
        "fn f(p: &MaybeUninit<u8>) { p.write(7u8); }",
        "fn f(p: &MaybeUninit<u8>) { (*p).write(7u8); }",
        "fn f(b: &[MaybeUninit<u8>]) { b[0].write(7u8); }",
        "fn f(b: &[MaybeUninit<u8>]) { unsafe { b.get_unchecked_mut(0).write(7u8); } }",
    ] {
        rejected(&format!("use core::mem::MaybeUninit; {body}"), "cannot write through a shared reference");
    }
    rejected(
        "use core::mem::MaybeUninit; fn f(b: [MaybeUninit<u8>; 2]) { b[0].write(7u8); }",
        "cannot write to an immutable binding",
    );
}

#[test]
fn shared_slice_cannot_become_mutable_array() {
    rejected(
        "fn f(b: &[u8]) { let a: &mut [u8; 2] = b.try_into().unwrap(); }",
        "cannot convert a shared slice to a mutable array reference",
    );
}

#[test]
fn static_byte_length_must_match() {
    rejected(
        r#"static D: [u8; 3] = (*b"1234");"#,
        "byte string length does not match static array",
    );
}
