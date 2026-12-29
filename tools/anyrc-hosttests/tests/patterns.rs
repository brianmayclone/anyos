//! Patterns, conditions and comparisons.
mod common;

common::runs! {
    imported_variants = 17, r#"
        mod device { pub enum State { Idle, Ready, Count(u32) } }
        fn value(state: device::State) -> u32 {
            match state {
                device::State::Ready => 10,
                device::State::Count(n) => n,
                _ => 0,
            }
        }
        #[no_mangle] pub extern "C" fn probe() -> u32 {
            use device::State::{Ready as Active, Count as Total};
            value(Active) + value(Total(7))
        }"#;
    imported_variant_patterns = 127, r#"
        mod device { pub enum State { Idle, Ready, Count(u32) } }
        fn value(state: device::State) -> u32 {
            use device::State::{Ready as Active, Count as Total};
            match state {
                Active => 2,
                Total(n) => n,
                _ => 1,
            }
        }
        #[no_mangle] pub extern "C" fn probe() -> u32 {
            value(device::State::Idle) * 100 + value(device::State::Ready) * 10
                + value(device::State::Count(7))
        }"#;
    imported_variant_lowercase = 13, r#"
        enum Flag { Off, On }
        fn value(flag: Flag) -> u32 {
            use Flag::On as enabled;
            match flag { enabled => 3, _ => 1 }
        }
        #[no_mangle] pub extern "C" fn probe() -> u32 {
            value(Flag::Off) * 10 + value(Flag::On)
        }"#;
    guard = 21, r#"
        fn kind(v: u32) -> u32 { match v { 0 => 0, n if n > 10 => 2, _ => 1 } }
        #[no_mangle] pub extern "C" fn probe() -> u32 { kind(11) * 10 + kind(3) + kind(0) }"#;
    alternatives = 110, r#"
        fn hit(v: u32) -> u32 { match v { 1 | 3 | 5 => 1, _ => 0 } }
        #[no_mangle] pub extern "C" fn probe() -> u32 { hit(5) * 100 + hit(1) * 10 + hit(4) }"#;
    negative_integer_pattern = 10, r#"
        fn hit(v: i32) -> u32 { match v { 1 => { 2 } -11 => 1, _ => 0 } }
        #[no_mangle] pub extern "C" fn probe() -> u32 { hit(-11) * 10 + hit(11) }"#;
    open_ranges = 43, r#"
        fn width(c: u8) -> u32 { match c { 0xf0.. => 4, 0xe0.. => 3, _ => 1 } }
        #[no_mangle] pub extern "C" fn probe() -> u32 { width(0xf0) * 10 + width(0xef) }"#;
    ranges = 321, r#"
        fn kind(c: u8) -> u32 { match c { b'0'..=b'9' => 1, b'a'..=b'f' | b'A'..=b'F' => 2, _ => 3 } }
        #[no_mangle] pub extern "C" fn probe() -> u32 { kind(b'z') * 100 + kind(b'F') * 10 + kind(b'9') }"#;
    name_for_number = 14, r#"#[no_mangle] pub extern "C" fn probe() -> u32 { let v = 7u32; match v { 0 => 1, other => other * 2 } }"#;
    whole_and_part = 57, r#"#[no_mangle] pub extern "C" fn probe() -> u32 { match 5u32 { n @ 1..=6 => n * 10 + 7, _ => 0 } }"#;
    constants = 12, r#"
        const FIRST: u32 = 4; const LAST: u32 = 9;
        fn kind(v: u32) -> u32 { match v { FIRST => 1, LAST => 2, _ => 3 } }
        #[no_mangle] pub extern "C" fn probe() -> u32 { kind(4) * 10 + kind(9) }"#;
    texts = 213, r#"
        fn kind(v: &str) -> u32 { match v { "one" => 1, "three" => 3, _ => 2 } }
        #[no_mangle] pub extern "C" fn probe() -> u32 { kind("two") * 100 + kind("one") * 10 + kind("three") }"#;
    nested = 42, r#"
        enum Shape { Point, Rect { width: u32, height: u32 }, Pair(Option<u32>, (u8, u32)) }
        fn size(s: &Shape) -> u32 { match s { Shape::Point => 0, Shape::Rect { height, width: 3 } => *height, Shape::Rect { .. } => 1, Shape::Pair(Some(n), (2, m)) => n + m, Shape::Pair(..) => 5 } }
        #[no_mangle] pub extern "C" fn probe() -> u32 {
            size(&Shape::Point) + size(&Shape::Rect { height: 6, width: 3 }) + size(&Shape::Rect { width: 4, height: 9 }) + size(&Shape::Pair(Some(10), (2, 20))) + size(&Shape::Pair(None, (2, 7))) }"#;
    change_through_reference = 9, r#"
        enum Cell { Empty, Full(u32) }
        fn add(c: &mut Cell) { if let Cell::Full(n) = c { *n += 4; } }
        #[no_mangle] pub extern "C" fn probe() -> u32 { let mut c = Cell::Full(5); add(&mut c); match c { Cell::Full(n) => n, Cell::Empty => 0 } }"#;
    tuples = 35, r#"
        fn pick(p: (u32, bool, u32)) -> u32 { match p { (_, false, n) => n, (a, true, 0) => a, (first, ..) => first * 10 } }
        #[no_mangle] pub extern "C" fn probe() -> u32 { pick((1, false, 2)) + pick((3, true, 0)) + pick((3, true, 1)) }"#;
    recursive_string_rest = 1, r#"
        fn single(words: &[&str]) -> bool {
            match *words {
                ["!", ref rest @ ..] => !single(rest),
                [word] => !word.is_empty(),
                _ => false,
            }
        }
        #[no_mangle] pub extern "C" fn probe() -> u32 {
            (single(&["yes"]) && !single(&["!", "yes"]) && single(&["!", "!", "yes"])
                && single(&["!"]) && !single(&[""]) && !single(&["a", "b"])) as u32
        }"#;
    explicit_rest = 1, r#"
        fn tail(s: &[u32]) -> u32 {
            match *s {
                [_, ref part @ .., _] => {
                    if part.len() == 0 { 0 } else { part[0] * 10 + part.len() as u32 }
                }
                _ => 99,
            }
        }
        #[no_mangle] pub extern "C" fn probe() -> u32 {
            (tail(&[1, 5, 6, 8]) == 52 && tail(&[1, 2]) == 0 && tail(&[1]) == 99) as u32
        }"#;
    middle_slice = 20, r#"
        fn middle(s: &[u32]) -> u32 {
            match s { [_, part @ .., _] => part.len() as u32, _ => 99 }
        }
        #[no_mangle] pub extern "C" fn probe() -> u32 {
            middle(&[1, 2, 3, 4]) * 10 + middle(&[5, 6])
        }"#;
    elements = 1494, r#"
        fn pick(s: &[u32]) -> u32 { match s { [] => 4, [one] => *one, [first, .., last] => first * 10 + last } }
        fn left(s: &[u32]) -> u32 { match s { [_, rest @ ..] => rest.len() as u32, _ => 0 } }
        #[no_mangle] pub extern "C" fn probe() -> u32 { pick(&[]) + pick(&[90]) + pick(&[1, 7, 4]) * 100 - left(&[1, 2, 3]) + left(&[]) + 2 }"#;
    while_let = 6, r#"
        fn below(n: u32) -> Option<u32> { if n > 0 { Some(n - 1) } else { None } }
        #[no_mangle] pub extern "C" fn probe() -> u32 { let mut n = 4; let mut sum = 0; while let Some(next) = below(n) { sum += next; n = next; } sum }"#;
    only_if_needed = 2, r#"
        static mut CALLS: u32 = 0;
        fn called(v: bool) -> bool { unsafe { CALLS += 1; } v }
        #[no_mangle] pub extern "C" fn probe() -> u32 { let a = called(false) && called(true); let b = called(true) || called(true); if a || !b { 100 } else { unsafe { CALLS } } }"#;
    equal_texts = 1, r#"
        fn same(a: &str, b: &str) -> bool { a == b }
        #[no_mangle] pub extern "C" fn probe() -> u32 { (same("abc", "abc") && !same("abc", "abd") && !same("abc", "ab") && "x" != "y") as u32 }"#;
    equal_parts = 1, r#"
        #[no_mangle] pub extern "C" fn probe() -> u32 { let a = [1u8, 2, 3, 4]; let b = [2u8, 3]; (&a[1..3] == &b[..] && a[2..] != b[..] && a == [1, 2, 3, 4]) as u32 }"#;
    equal_values = 1, r#"
        #[derive(PartialEq)] enum Kind { None, One(u32), Two { a: u8, b: u32 } }
        #[derive(PartialEq)] struct Pair { kind: Kind, n: u32 }
        #[no_mangle] pub extern "C" fn probe() -> u32 {
            let a = Pair { kind: Kind::Two { a: 1, b: 2 }, n: 3 }; let b = Pair { kind: Kind::Two { a: 1, b: 5 }, n: 3 };
            (a != b && Kind::One(4) == Kind::One(4) && Kind::None != Kind::One(0) && (1u32, 2u8) == (1, 2) && Some(3u32) != None) as u32 }"#;
    equal_by_own_rule = 1, r#"
        struct Tens(u32);
        impl PartialEq for Tens { fn eq(&self, other: &Tens) -> bool { self.0 / 10 == other.0 / 10 } }
        #[no_mangle] pub extern "C" fn probe() -> u32 { (Tens(31) == Tens(38) && Tens(31) != Tens(41)) as u32 }"#;
}
