//! Repeated vector elements and dynamic lengths on x86-64.
mod common;

const SOURCE: &str = r#"
    fn value(trace: &mut u32) -> u8 {
        *trace = *trace * 10 + 1;
        37
    }
    fn count(trace: &mut u32, n: usize) -> usize {
        *trace = *trace * 10 + 2;
        n
    }
    fn check(n: usize) -> bool {
        let mut trace = 0u32;
        let v = vec![value(&mut trace); count(&mut trace, n)];
        if trace != 12 || v.len() != n || v.capacity() != n { return false; }
        let mut i = 0usize;
        while i < n {
            if v[i] != 37 { return false; }
            i += 1;
        }
        true
    }
    #[no_mangle] pub extern "C" fn probe() -> u32 {
        let mut trace = 0u32;
        let mut x = 17u8;
        let saved = vec![x; { x = 29; 2 }];
        let typed: Vec<u16> = vec![513; 4];
        let empty = vec![value(&mut trace); 0];
        let mut words = vec![0x87654321u32; 3];
        words[1] = 9u32;
        let halves = vec![-257i16; 2];
        let pairs = vec![[0x12345678u32, 0x87654321u32]; 3];
        let wide = vec![0x1234567887654321u64; 2];
        (saved[1] == 17 && x == 29 && typed[3] == 513 && trace == 1 && empty.len() == 0 && check(0) && check(1) && check(4)
            && halves[1] == -257i16 && words[0] == 0x87654321u32
            && words[1] == 9 && words[2] == 0x87654321u32
            && pairs[0][0] == 0x12345678u32 && pairs[2][1] == 0x87654321u32
            && wide[1] == 0x1234567887654321u64) as u32
    }
"#;

#[test]
fn repeat_values_and_counts_are_evaluated_once() {
    assert_eq!(common::run("vec_repeat", SOURCE), 1);
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
#[test]
fn invalid_vector_sizes_and_indices_trap() {
    use std::os::unix::process::ExitStatusExt;
    for (name, body) in [
        ("vec_overflow", "let v = vec![7u64; 1usize << 61]; v.len() as u32"),
        ("vec_past_end", "let v = vec![7u32; 2]; v[2]"),
        ("vec_empty", "let v = vec![7u32; 0]; v[0]"),
    ] {
        let src = format!("pub extern \"C\" fn probe() -> u32 {{ {body} }}");
        let done = common::execute(name, &src);
        assert_eq!(done.status.signal(), Some(4), "{name}: {:?}", done.status);
    }
}
