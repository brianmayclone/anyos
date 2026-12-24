#![no_std]
#![no_main]

anyos_std::entry!(main);

fn main() {
    let mut args_buf = [0u8; anyos_std::process::ARGS_MAX];
    let raw = anyos_std::process::args(&mut args_buf);
    let args = anyos_std::args::parse(raw, b"");

    if raw.contains("--help") {
        anyos_std::println!("rev - Reverse lines of text\n\nUsage: rev [FILE]");
        return;
    }

    let fd = if args.pos_count > 0 {
        let path = args.positional[0];
        let f = anyos_std::fs::open(path, 0);
        if f == u32::MAX {
            anyos_std::println!("rev: cannot open '{}'", path);
            return;
        }
        f
    } else {
        0 // stdin
    };

    let mut reader = anyos_std::lines::LineReader::new(fd);
    let mut out = anyos_std::lines::OutBuf::new(1);
    let mut rev_buf: anyos_std::Vec<u8> = anyos_std::Vec::new();
    while let Some(line) = reader.next_line() {
        rev_buf.clear();
        match core::str::from_utf8(line) {
            Ok(text) => {
                let mut tmp = [0u8; 4];
                for ch in text.chars().rev() {
                    rev_buf.extend_from_slice(ch.encode_utf8(&mut tmp).as_bytes());
                }
            }
            Err(_) => rev_buf.extend(line.iter().rev()),
        }
        out.write_line(&rev_buf);
    }
    drop(out);
    if fd != 0 {
        anyos_std::fs::close(fd);
    }
}
