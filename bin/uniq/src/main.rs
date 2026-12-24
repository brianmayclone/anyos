#![no_std]
#![no_main]

anyos_std::entry!(main);

fn to_lower(b: u8) -> u8 {
    if b >= b'A' && b <= b'Z' {
        b + 32
    } else {
        b
    }
}

fn eq_ci(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b.iter()).all(|(&x, &y)| to_lower(x) == to_lower(y))
}

fn emit(out: &mut anyos_std::lines::OutBuf, prev: &[u8], count: u64, count_mode: bool, dups_only: bool) {
    if count == 0 || (dups_only && count <= 1) {
        return;
    }
    if count_mode {
        out.write(anyos_std::format!("{:>7} ", count).as_bytes());
    }
    out.write_line(prev);
}

fn main() {
    let mut args_buf = [0u8; anyos_std::process::ARGS_MAX];
    let raw = anyos_std::process::args(&mut args_buf);
    let args = anyos_std::args::parse(raw, b"");

    if raw.contains("--help") {
        anyos_std::println!("uniq - Filter duplicate lines\n\nUsage: uniq [FILE]\n\nOptions:\n  -c             Prefix lines with occurrence count\n  -d             Only show duplicate lines\n  -i             Case-insensitive comparison");
        return;
    }

    let count_mode = args.has(b'c');
    let dups_only = args.has(b'd');
    let ignore_case = args.has(b'i');

    let fd = if args.pos_count > 0 {
        let path = args.positional[0];
        let f = anyos_std::fs::open(path, 0);
        if f == u32::MAX {
            anyos_std::println!("uniq: cannot open '{}'", path);
            return;
        }
        f
    } else {
        0 // stdin
    };

    // Streaming: only the previous line is kept in memory.
    let mut reader = anyos_std::lines::LineReader::new(fd);
    let mut out = anyos_std::lines::OutBuf::new(1);
    let mut prev: anyos_std::Vec<u8> = anyos_std::Vec::new();
    let mut count: u64 = 0;

    while let Some(line) = reader.next_line() {
        let same = count > 0
            && if ignore_case {
                eq_ci(line, &prev)
            } else {
                line == &prev[..]
            };
        if same {
            count += 1;
        } else {
            emit(&mut out, &prev, count, count_mode, dups_only);
            prev.clear();
            prev.extend_from_slice(line);
            count = 1;
        }
    }
    emit(&mut out, &prev, count, count_mode, dups_only);
    drop(out);
    if fd != 0 {
        anyos_std::fs::close(fd);
    }
}
