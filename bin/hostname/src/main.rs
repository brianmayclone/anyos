#![no_std]
#![no_main]

anyos_std::entry!(main);

fn main() -> u32 {
    let mut args_buf = [0u8; anyos_std::process::ARGS_MAX];
    let raw = anyos_std::process::args(&mut args_buf);
    if raw.contains("--help") {
        anyos_std::println!("hostname - Print the name of the computer\n\nUsage: hostname");
        return 0;
    }

    let mut name = [0u8; 64];
    let len = anyos_std::sys::get_hostname(&mut name) as usize;
    match name.get(..len).and_then(|n| core::str::from_utf8(n).ok()) {
        Some(name) => {
            anyos_std::println!("{name}");
            0
        }
        None => 1,
    }
}
