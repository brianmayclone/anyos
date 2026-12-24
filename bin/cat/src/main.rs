#![no_std]
#![no_main]

anyos_std::entry!(main);

use anyos_std::lines::OutBuf;

/// Copies the bytes as they are.
fn copy(fd: u32) {
    let mut buf = [0u8; 16 * 1024];
    let mut out = OutBuf::new(1);
    loop {
        match anyos_std::fs::read(fd, &mut buf) {
            0 | u32::MAX => return,
            n => out.write(&buf[..n as usize]),
        }
        out.flush();
    }
}

fn cat_fd(fd: u32, number: bool, number_nonblank: bool, show_ends: bool, line_num: &mut u32) {
    if !number && !number_nonblank && !show_ends {
        return copy(fd);
    }
    let mut buf = [0u8; 4096];
    let mut out = OutBuf::new(1);
    let mut at_start = true;
    loop {
        let n = anyos_std::fs::read(fd, &mut buf);
        if n == 0 || n == u32::MAX {
            break;
        }
        for &b in &buf[..n as usize] {
            if at_start && (!number_nonblank || b != b'\n') && (number || number_nonblank) {
                *line_num += 1;
                out.write(anyos_std::format!("{:>6}\t", *line_num).as_bytes());
            }
            at_start = b == b'\n';
            if at_start && show_ends {
                out.write(b"$");
            }
            out.write(&[b]);
        }
        out.flush();
    }
}

fn main() -> u32 {
    let mut args_buf = [0u8; anyos_std::process::ARGS_MAX];
    let raw = anyos_std::process::args(&mut args_buf);
    let args = anyos_std::args::parse(raw, b"");

    if raw.contains("--help") {
        anyos_std::println!("cat - Concatenate and print files\n\nUsage: cat [FILE...]\n\nOptions:\n  -n             Number all output lines\n  -b             Number non-blank output lines\n  -E             Show $ at end of each line");
        return 0;
    }

    let number = args.has(b'n');
    let number_nonblank = args.has(b'b');
    let show_ends = args.has(b'E');

    let mut line_num: u32 = 0;
    let mut status = 0;

    if args.pos_count == 0 {
        // stdin
        cat_fd(0, number, number_nonblank, show_ends, &mut line_num);
        return 0;
    }

    for i in 0..args.pos_count {
        let path = args.positional[i];
        let fd = anyos_std::fs::open(path, 0);
        if fd == u32::MAX {
            status = 1;
            anyos_std::eprintln!("cat: {}: No such file or directory", path);
            continue;
        }
        cat_fd(fd, number, number_nonblank, show_ends, &mut line_num);
        anyos_std::fs::close(fd);
    }
    status
}
