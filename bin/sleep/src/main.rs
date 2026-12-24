#![no_std]
#![no_main]

anyos_std::entry!(main);

fn main() {
    let mut _help_buf = [0u8; 256];
    let _help_raw = anyos_std::process::args(&mut _help_buf);
    if _help_raw.contains("--help") {
        anyos_std::println!("sleep - Pause for specified time\n\nUsage: sleep MILLISECONDS");
        return;
    }

    let mut args_buf = [0u8; anyos_std::process::ARGS_MAX];
    let args = anyos_std::process::args(&mut args_buf).trim();

    if args.is_empty() {
        anyos_std::println!("Usage: sleep <milliseconds>");
        return;
    }

    // Parse number
    let mut ms = 0u32;
    for b in args.bytes() {
        if b >= b'0' && b <= b'9' {
            ms = ms * 10 + (b - b'0') as u32;
        } else {
            anyos_std::println!("sleep: invalid number '{}'", args);
            return;
        }
    }

    anyos_std::process::sleep(ms);
}
