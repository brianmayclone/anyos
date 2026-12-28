//! Generic types whose methods take functions, as Option and Result do.
mod common;

common::runs! {
    own_none = 1, r#"
        enum Maybe<T> { No, Yes(T) }
        impl<T> Maybe<T> { fn is_no(&self) -> bool { match self { Maybe::No => true, Maybe::Yes(_) => false } } }
        #[no_mangle] pub extern "C" fn probe() -> u32 { let a: Maybe<u8> = Maybe::No; let b = Maybe::Yes(5u8); (a.is_no() && !b.is_no()) as u32 }"#;
    own_default = 12, r#"
        enum Maybe<T> { No, Yes(T) }
        impl<T> Maybe<T> { fn or(self, other: T) -> T { match self { Maybe::No => other, Maybe::Yes(v) => v } } }
        #[no_mangle] pub extern "C" fn probe() -> u32 { let a: Maybe<u32> = Maybe::No; a.or(7) + Maybe::Yes(5u32).or(9) }"#;
    own_map = 50, r#"
        enum Maybe<T> { No, Yes(T) }
        impl<T> Maybe<T> { fn map<U, F: FnOnce(T) -> U>(self, f: F) -> Maybe<U> { match self { Maybe::No => Maybe::No, Maybe::Yes(v) => Maybe::Yes(f(v)) } } }
        fn ten(v: u32) -> u32 { v * 10 }
        #[no_mangle] pub extern "C" fn probe() -> u32 { match Maybe::Yes(5u32).map(ten) { Maybe::Yes(v) => v, Maybe::No => 0 } }"#;
    own_map_closure = 53, r#"
        enum Maybe<T> { No, Yes(T) }
        impl<T> Maybe<T> { fn map<U, F: FnOnce(T) -> U>(self, f: F) -> Maybe<U> { match self { Maybe::No => Maybe::No, Maybe::Yes(v) => Maybe::Yes(f(v)) } } }
        #[no_mangle] pub extern "C" fn probe() -> u32 { let add = 3u32; match Maybe::Yes(5u32).map(|v| v * 10 + add) { Maybe::Yes(v) => v, Maybe::No => 0 } }"#;
    own_two_words = 6, r#"
        enum Maybe<T> { No, Yes(T) }
        impl<T> Maybe<T> { fn or(self, other: T) -> T { match self { Maybe::No => other, Maybe::Yes(v) => v } } }
        #[no_mangle] pub extern "C" fn probe() -> u32 { let a: Maybe<&str> = Maybe::No; let b = Maybe::Yes("abcd"); (a.or("xy").len() + b.or("z").len()) as u32 }"#;
    none = 1, r#"
        #[no_mangle] pub extern "C" fn probe() -> u32 { let a: Option<u32> = None; let b = Some(4u32); (a.is_none() && !a.is_some() && b.is_some() && !b.is_none()) as u32 }"#;
    unwrap = 4, r#"#[no_mangle] pub extern "C" fn probe() -> u32 { let b = Some(4u32); b.unwrap() }"#;
    unwrap_or = 47, r#"
        #[no_mangle] pub extern "C" fn probe() -> u32 { let a: Option<u32> = None; let b = Some(4u32); let r: Result<u32, u8> = Err(1); b.unwrap_or(9) * 10 + a.unwrap_or(5) + r.unwrap_or(2) }"#;
    result = 1, r#"
        #[no_mangle] pub extern "C" fn probe() -> u32 { let a: Result<u32, u8> = Ok(3); let b: Result<u32, u8> = Err(2); (a.is_ok() && b.is_err() && b.ok().is_none() && a.err().is_none() && a.ok() == Some(3)) as u32 }"#;
    take = 34, r#"
        #[no_mangle] pub extern "C" fn probe() -> u32 { let mut a = Some(3u32); let b = a.take(); let c = a.replace(4); if c.is_none() { b.unwrap() * 10 + a.unwrap() } else { 0 } }"#;
    text = 5, r#"#[no_mangle] pub extern "C" fn probe() -> u32 { let a = Some("hello"); a.unwrap().len() as u32 }"#;
    map = 41, r#"
        fn ten(v: u32) -> u32 { v * 10 }
        #[no_mangle] pub extern "C" fn probe() -> u32 { let a = Some(4u32); let n: Option<u32> = None; a.map(ten).unwrap() + n.map(ten).unwrap_or(1) }"#;
    and_then = 5, r#"
        fn half(v: u32) -> Option<u32> { if v % 2 == 0 { Some(v / 2) } else { None } }
        #[no_mangle] pub extern "C" fn probe() -> u32 { Some(8u32).and_then(half).unwrap() + Some(3u32).and_then(half).unwrap_or(1) }"#;
    question_mark = 13, r#"
        fn next(v: Option<u32>) -> Option<u32> { let v = v?; Some(v + 1) }
        #[no_mangle] pub extern "C" fn probe() -> u32 { next(Some(2)).unwrap() + next(None).unwrap_or(10) }"#;
    result_question_mark = 37, r#"
        fn next(v: Result<u32, u32>) -> Result<u32, u32> { let n = v?; Ok(n + 1) }
        #[no_mangle] pub extern "C" fn probe() -> u32 {
            next(Ok(2)).unwrap() * 10 + next(Err(7)).unwrap_err()
        }"#;
    ok_or = 27, r#"
        #[no_mangle] pub extern "C" fn probe() -> u32 { let n: Option<u32> = None; let a = match n.ok_or(7u32) { Ok(_) => 0, Err(e) => e }; let b = match Some(2u32).ok_or(7u32) { Ok(v) => v, Err(_) => 0 }; a + b * 10 }"#;
}
