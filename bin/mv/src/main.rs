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

    if let Err(action) = move_file(src, dst) {
        anyos_std::println!("mv: cannot {}, '{}' stays", action, src);
        anyos_std::process::exit(1);
    }
}

fn move_file(src: &str, dst: &str) -> Result<(), &'static str> {
    use anyos_std::fs;

    let (mut from, mut to) = ([0u32; 7], [0u32; 7]);
    if fs::lstat(src, &mut from) != 0 {
        return Err("open the source");
    }
    let same = fs::same_file(src, dst);
    let exists = fs::lstat(dst, &mut to) == 0;
    // Renaming would replace an empty folder.
    if exists && !same && (from[0] == 1 || to[0] == 1) {
        return Err("replace a folder");
    }
    if fs::rename(src, dst) == 0 {
        return Ok(());
    }
    if same || from[0] == 1 || from[2] & 1 != 0 {
        return Err("rename");
    }

    // Another volume. The source is removed when all of it has arrived.
    let input = fs::open(src, 0);
    if input == u32::MAX {
        return Err("open the source");
    }
    let output = fs::open(dst, fs::O_WRITE | fs::O_CREATE | fs::O_TRUNC);
    if output == u32::MAX {
        fs::close(input);
        return Err("create the target");
    }
    let mut buf = anyos_std::vec![0u8; 256 * 1024];
    let copied = loop {
        let len = fs::read(input, &mut buf) as usize;
        // Errors are far larger than any block.
        let Some(mut data) = buf.get(..len) else { break Err("read the source") };
        if data.is_empty() {
            break Ok(());
        }
        while !data.is_empty() {
            let len = fs::write(output, data) as usize;
            if len == 0 || len > data.len() {
                break;
            }
            data = &data[len..];
        }
        if !data.is_empty() {
            break Err("write the target");
        }
    };
    fs::close(input);
    let closed = fs::close(output) == 0;
    let copied = copied.and(if closed { Ok(()) } else { Err("write the target") });
    if copied.is_err() {
        if !exists {
            fs::unlink(dst);
        }
        return copied;
    }
    if fs::unlink(src) == u32::MAX {
        return Err("remove the source after copying");
    }
    Ok(())
}
