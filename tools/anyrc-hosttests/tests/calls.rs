//! Arguments and results of every size, and names that builtins have too.
mod common;

common::runs! {
    choose_function = 1234, r#"
        fn first(a: &str, b: &str, x: u32, y: u32) -> u32 { a.len() as u32 * 10 + x }
        fn second(a: &str, b: &str, x: u32, y: u32) -> u32 { b.len() as u32 * 10 + y }
        fn choose(flag: bool) -> u32 {
            let call = if flag { first } else { second };
            call("a", "bbb", 2, 4)
        }
        #[no_mangle] pub extern "C" fn probe() -> u32 { choose(true) * 100 + choose(false) }"#;
    pair = 2345, r#"
        fn halves(v: u32) -> (u32, u32) { (v / 100, v % 100) }
        #[no_mangle] pub extern "C" fn probe() -> u32 { let (a, b) = halves(2345); a * 100 + b }"#;
    three_numbers = 123, r#"
        fn three(v: u64) -> (u64, u64, u64) { (v, v + 1, v + 2) }
        #[no_mangle] pub extern "C" fn probe() -> u32 { let t = three(1); (t.0 * 100 + t.1 * 10 + t.2) as u32 }"#;
    unequal_parts = 1006, r#"
        fn parts(text: &str) -> (&str, u32, u8) { (text, 1000, 3) }
        #[no_mangle] pub extern "C" fn probe() -> u32 { let t = parts("abc"); t.0.len() as u32 + t.1 + t.2 as u32 }"#;
    large_struct = 15, r#"
        struct Many { a: u64, b: u64, c: u64, d: u64, e: u64 }
        fn many(v: u64) -> Many { Many { a: v, b: v + 1, c: v + 2, d: v + 3, e: v + 4 } }
        fn sum(m: Many) -> u64 { m.a + m.b + m.c + m.d + m.e }
        #[no_mangle] pub extern "C" fn probe() -> u32 { let m = many(1); sum(m) as u32 }"#;
    nine_arguments = 987654321, r#"
        fn nine(a: u32, b: u32, c: u32, d: u32, e: u32, f: u32, g: u32, h: u32, i: u32) -> u32 {
            a + b * 10 + c * 100 + d * 1000 + e * 10000 + f * 100000 + g * 1000000 + h * 10000000 + i * 100000000
        }
        #[no_mangle] pub extern "C" fn probe() -> u32 { nine(1, 2, 3, 4, 5, 6, 7, 8, 9) }"#;
    large_between_small = 1234, r#"
        struct Three { a: u64, b: u64, c: u64 }
        fn mixed(first: u32, t: Three, last: u32) -> u32 { first * 1000 + (t.a * 100 + t.b * 10 + t.c) as u32 * 0 + last + (t.a + t.b + t.c) as u32 }
        #[no_mangle] pub extern "C" fn probe() -> u32 { mixed(1, Three { a: 100, b: 80, c: 50 }, 4) }"#;
    slice_as_last_register = 28, r#"
        fn f(a: u32, b: u32, c: u32, d: u32, e: u32, s: &str, g: u32) -> u32 { a + b + c + d + e + s.len() as u32 + g }
        #[no_mangle] pub extern "C" fn probe() -> u32 { f(1, 2, 3, 4, 5, "seven", 8) }"#;
    result_through_method = 7, r#"
        struct Three { a: u64, b: u64, c: u64 }
        impl Three { fn next(&self) -> Three { Three { a: self.a + 1, b: self.b + 1, c: self.c + 1 } } }
        #[no_mangle] pub extern "C" fn probe() -> u32 { let t = Three { a: 1, b: 2, c: 3 }.next().next(); (t.a + t.b * 2 - t.c + 1) as u32 + 0 }"#;
    fields_in_another_order = 12, r#"
        struct Two { a: u32, b: u32 }
        #[no_mangle] pub extern "C" fn probe() -> u32 { let t = Two { b: 2, a: 1 }; t.a * 10 + t.b }"#;
    rest_of_another_value = 72, r#"
        struct Two { a: u32, b: u32 }
        #[no_mangle] pub extern "C" fn probe() -> u32 { let t = Two { a: 1, b: 2 }; let u = Two { a: 7, ..t }; u.a * 10 + u.b }"#;
    own_function_named_like_a_builtin = 43, r#"
        fn split(v: u32) -> u32 { v + 1 }
        fn len(v: u32) -> u32 { v * 2 }
        #[no_mangle] pub extern "C" fn probe() -> u32 { split(len(21)) }"#;
    builtin_beside_own_function = 6, r#"
        fn len(v: u32) -> u32 { v * 2 }
        #[no_mangle] pub extern "C" fn probe() -> u32 { "four".len() as u32 + len(1) }"#;
    function_value = 33, r#"
        fn pair(v: u32) -> (u32, u32) { (v, v * 10) }
        fn apply(f: fn(u32) -> (u32, u32)) -> u32 { let p = f(3); p.0 + p.1 }
        #[no_mangle] pub extern "C" fn probe() -> u32 { apply(pair) }"#;
}
