#![no_std]
#![no_main]

anyos_std::entry!(main);

fn main() {
    let mut args_buf = [0u8; 256];
    let raw = anyos_std::process::args(&mut args_buf);
    if raw.contains("--help") {
        anyos_std::println!("uname - Print system information\n\nUsage: uname\n\nOptions:\n  -a             Print all information\n  -v             Print the commit of the running kernel");
        return;
    }

    if raw.trim() == "-v" {
        match anyos_std::sys::kernel_source() {
            Some(s) if s.changed => anyos_std::println!("{} (changed)", s.commit),
            Some(s) => anyos_std::println!("{}", s.commit),
            None => anyos_std::println!("unknown"),
        }
        return;
    }

    if raw.contains("-a") || raw.contains("--all") {
        let cpus = anyos_std::sys::cpu_count();
        anyos_std::println!(".anyOS {} x86_64 {} CPU(s)", env!("ANYOS_VERSION"), cpus);
    } else {
        anyos_std::println!(".anyOS");
    }
}
