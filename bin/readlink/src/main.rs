#![no_std]
#![no_main]

anyos_std::entry!(main);

fn main() {
    let mut _help_buf = [0u8; 256];
    let _help_raw = anyos_std::process::args(&mut _help_buf);
    if _help_raw.contains("--help") {
        anyos_std::println!("readlink - Print symlink target\n\nUsage: readlink FILE");
        return;
    }

    let mut args_buf = [0u8; anyos_std::process::ARGS_MAX];
    let path = anyos_std::process::args(&mut args_buf).trim();

    if path.is_empty() {
        anyos_std::println!("Usage: readlink FILE");
        return;
    }

    let mut buf = [0u8; 256];
    let n = anyos_std::fs::readlink(path, &mut buf);
    if n == u32::MAX {
        anyos_std::println!("readlink: {}: Not a symbolic link", path);
        return;
    }

    let target = core::str::from_utf8(&buf[..n as usize]).unwrap_or("?");
    anyos_std::println!("{}", target);
}
