#![no_std]
#![no_main]

anyos_std::entry!(main);

use anyos_std::lines::OutBuf;

/// Prints the bytes up to the place that `end` finds in a block.
fn head(fd: u32, mut end: impl FnMut(&[u8]) -> Option<usize>) {
    let mut buf = [0u8; 4096];
    let mut out = OutBuf::new(1);
    loop {
        let n = match anyos_std::fs::read(fd, &mut buf) {
            0 | u32::MAX => return,
            n => n as usize,
        };
        let end = end(&buf[..n]);
        out.write(&buf[..end.unwrap_or(n)]);
        if end.is_some() {
            return;
        }
        out.flush();
    }
}

fn head_lines(fd: u32, mut lines: u32) {
    if lines == 0 {
        return;
    }
    head(fd, |data| {
        for (i, _) in data.iter().enumerate().filter(|(_, b)| **b == b'\n') {
            lines -= 1;
            if lines == 0 {
                return Some(i + 1);
            }
        }
        None
    });
}

fn head_bytes(fd: u32, bytes: u32) {
    let mut left = bytes as usize;
    if left == 0 {
        return;
    }
    head(fd, |data| {
        let take = left.min(data.len());
        left -= take;
        (left == 0).then_some(take)
    });
}

fn main() -> u32 {
    let mut args_buf = [0u8; anyos_std::process::ARGS_MAX];
    let raw = anyos_std::process::args(&mut args_buf);
    let args = anyos_std::args::parse(raw, b"nc");

    if raw.contains("--help") {
        anyos_std::println!("head - Print first lines of files\n\nUsage: head [FILE]\n\nOptions:\n  -n NUM, -NUM   Number of lines (default: 10)\n  -c NUM         Number of bytes");
        return 0;
    }

    let max_lines = args.opt_u32(b'n', args.number().unwrap_or(10));
    let byte_mode = args.opt(b'c');

    let fd = if args.pos_count > 0 {
        let path = args.positional[0];
        let f = anyos_std::fs::open(path, 0);
        if f == u32::MAX {
            anyos_std::eprintln!("head: cannot open '{}'", path);
            return 1;
        }
        f
    } else {
        0 // stdin
    };

    if byte_mode.is_some() {
        let max_bytes = args.opt_u32(b'c', 512);
        head_bytes(fd, max_bytes);
    } else {
        head_lines(fd, max_lines);
    }

    if fd != 0 {
        anyos_std::fs::close(fd);
    }
    0
}
