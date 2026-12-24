#![no_std]
#![no_main]

anyos_std::entry!(main);

fn main() {
    let mut _help_buf = [0u8; 256];
    let _help_raw = anyos_std::process::args(&mut _help_buf);
    if _help_raw.contains("--help") {
        anyos_std::println!("mv - Move or rename files\n\nUsage: mv SOURCE DEST");
        return;
    }

    let mut args_buf = [0u8; anyos_std::process::ARGS_MAX];
    let args = anyos_std::process::args(&mut args_buf).trim();
    let mut parts = args.splitn(2, ' ');
    let src = parts.next().unwrap_or("");
    let dst = parts.next().unwrap_or("").trim();

    if src.is_empty() || dst.is_empty() {
        anyos_std::println!("Usage: mv <source> <destination>");
        return;
    }

    // Copy source to destination
    let src_fd = anyos_std::fs::open(src, 0);
    if src_fd == u32::MAX {
        anyos_std::println!("mv: cannot open '{}'", src);
        return;
    }

    let dst_fd = anyos_std::fs::open(
        dst,
        anyos_std::fs::O_WRITE | anyos_std::fs::O_CREATE | anyos_std::fs::O_TRUNC,
    );
    if dst_fd == u32::MAX {
        anyos_std::println!("mv: cannot create '{}'", dst);
        anyos_std::fs::close(src_fd);
        return;
    }

    let mut buf = [0u8; 512];
    loop {
        let n = anyos_std::fs::read(src_fd, &mut buf);
        if n == 0 || n == u32::MAX {
            break;
        }
        anyos_std::fs::write(dst_fd, &buf[..n as usize]);
    }

    anyos_std::fs::close(src_fd);
    anyos_std::fs::close(dst_fd);

    // Remove source
    if anyos_std::fs::unlink(src) == u32::MAX {
        anyos_std::println!("mv: warning: copied but could not remove '{}'", src);
    }
}
