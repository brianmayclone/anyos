#![no_std]
#![no_main]

anyos_std::entry!(main);

fn main() {
    let mut args_buf = [0u8; anyos_std::process::ARGS_MAX];
    let raw = anyos_std::process::args(&mut args_buf);
    let args = anyos_std::args::tokenize(raw);
    if !args.is_empty() {
        anyos_std::println!("eject - Take the disc out of the system and open the tray\n\nUsage: eject");
        anyos_std::process::exit((args[0] != "--help") as u32);
    }
    if anyos_std::sys::disk_eject(anyos_std::sys::DISC) != 0 {
        anyos_std::println!("eject: there is no drive, or a file on the disc is still open");
        anyos_std::process::exit(1);
    }
}
