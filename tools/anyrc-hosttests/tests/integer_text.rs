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
}
