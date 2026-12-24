#![no_std]
#![no_main]

anyos_std::entry!(main);

fn main() {
    let mut args_buf = [0u8; anyos_std::process::ARGS_MAX];
    let raw = anyos_std::process::args(&mut args_buf);
    let args = anyos_std::args::tokenize(raw);
    if args.len() == 1 && args[0] == "--help" {
        anyos_std::println!("umount - Unmount a filesystem\n\nUsage: umount MOUNTPOINT");
        return;
    }
    if args.len() != 1 {
        anyos_std::println!("Usage: umount MOUNTPOINT");
        anyos_std::process::exit(1);
    }
    let result = anyos_std::fs::umount(&args[0]);
    if result != 0 {
        anyos_std::println!("umount: failed to unmount {}", args[0]);
        anyos_std::process::exit(1);
    }
}
