#![no_std]
#![no_main]

anyos_std::entry!(main);

fn main() {
    let mut _help_buf = [0u8; 256];
    let _help_raw = anyos_std::process::args(&mut _help_buf);
    if _help_raw.contains("--help") {
        anyos_std::println!("cp - Copy files\n\nUsage: cp SOURCE DEST");
        return;
    }

    let mut args_buf = [0u8; anyos_std::process::ARGS_MAX];
    let args = anyos_std::process::args(&mut args_buf).trim();
    let mut parts = args.splitn(2, ' ');
    let src = parts.next().unwrap_or("");
    let dst = parts.next().unwrap_or("").trim();

    if src.is_empty() || dst.is_empty() {
        anyos_std::println!("Usage: cp <source> <destination>");
        return;
    }

    // Opening the target empties it.
    if anyos_std::fs::same_file(src, dst) {
        anyos_std::println!("cp: '{}' and '{}' are the same file", src, dst);
        anyos_std::process::exit(1);
    }

    // Open source for reading
    let src_fd = anyos_std::fs::open(src, 0);
    if src_fd == u32::MAX {
        anyos_std::println!("cp: cannot open '{}'", src);
        return;
    }

    // Open destination for writing (create + truncate)
    let dst_fd = anyos_std::fs::open(
        dst,
        anyos_std::fs::O_WRITE | anyos_std::fs::O_CREATE | anyos_std::fs::O_TRUNC,
    );
    if dst_fd == u32::MAX {
        anyos_std::println!("cp: cannot create '{}'", dst);
        anyos_std::fs::close(src_fd);
        return;
    }

    // Large blocks. A system call for every sector would dominate the copy.
    let mut buf = anyos_std::vec![0u8; 256 * 1024];
    let failed = loop {
        let n = anyos_std::fs::read(src_fd, &mut buf) as usize;
        if n == 0 {
            break None;
        }
        // Errors are far larger than any block
        let Some(mut data) = buf.get(..n) else { break Some("read") };
        while !data.is_empty() {
            let n = anyos_std::fs::write(dst_fd, data) as usize;
            if n == 0 || n > data.len() {
                break;
            }
            data = &data[n..];
        }
        if !data.is_empty() {
            break Some("write");
        }
    };

    anyos_std::fs::close(src_fd);
    let closed = anyos_std::fs::close(dst_fd) == 0;
    if let Some(action) = failed.or((!closed).then_some("write")) {
        let path = if action == "read" { src } else { dst };
        anyos_std::println!("cp: cannot {} '{}'", action, path);
        anyos_std::process::exit(1);
    }
}
