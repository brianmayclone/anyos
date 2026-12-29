//! Iterating over Unicode scalar values in borrowed strings.
mod common;

common::runs! {
    chars_sum = 163, r#"
        #[no_mangle] pub extern "C" fn probe() -> u32 {
            let mut sum = 0u32;
            for c in "Ab".chars() { sum += c as u32; }
            sum
        }"#;
    chars_next = 1, r#"
        fn check(s: &str) -> bool {
            let mut iter = s.chars();
            iter.next() == Some('A') && iter.next() == Some('ä')
                && iter.next() == Some('中') && iter.next() == Some('🦀')
                && iter.next().is_none() && iter.next().is_none()
        }
        #[no_mangle] pub extern "C" fn probe() -> u32 {
            let mut empty = "".chars();
            (empty.next().is_none() && check("Aä中🦀")) as u32
        }"#;
    chars_mixed = 1, r#"
        fn sum(s: &str) -> u32 {
            let mut total = 0u32;
            for c in s.chars() { total += c as u32; }
            total
        }
        #[no_mangle] pub extern "C" fn probe() -> u32 {
            (sum("") == 0 && sum("Aä中🦀") == 65 + 228 + 20013 + 129408) as u32
        }"#;
}

common::runs! {
    concrete_iterator = 6, r#"
        struct Countdown { n: u32 }
        impl Countdown {
            fn next(&mut self) -> Option<u32> {
                if self.n == 0 { return None; }
                let n = self.n;
                self.n -= 1;
                Some(n)
            }
        }
        #[no_mangle] pub extern "C" fn probe() -> u32 {
            let count = Countdown { n: 3 };
            let mut sum = 0u32;
            for n in count { sum += n; }
            sum
        }"#;
}
