#![no_std]
#![no_main]

anyos_std::entry!(main);

fn profile(id: u32) -> &'static str {
    match id {
        0 => "saver",
        1 => "balanced",
        2 => "performance",
        _ => "unknown",
    }
}

/// Tenths of a degree
struct Celsius(i32);

impl core::fmt::Display for Celsius {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let value = self.0.unsigned_abs();
        write!(f, "{}{}.{} C", if self.0 < 0 { "-" } else { "" }, value / 10, value % 10)
    }
}

/// Every temperature and fan that anyOS can read on this computer
fn sensors() {
    use anyos_std::{println, sys};

    // NVMe disks answer later. The first call only asks them.
    let _ = sys::thermal_read(64);
    anyos_std::process::sleep(200);
    let temperatures = sys::thermal_read(64);
    for sensor in &temperatures {
        let (name, numbered) = match sensor.src_type {
            0 | 1 | 5 => ("Processor", false),
            2 | 3 => ("Board sensor", true),
            4 => ("Chipset", false),
            6 => ("NVMe disk", true),
            7 => ("Firmware sensor", true),
            _ => ("Other sensor", true),
        };
        if numbered {
            println!("{name} {}: {}", sensor.src_id, Celsius(sensor.temp_x10));
        } else {
            println!("{name}: {}", Celsius(sensor.temp_x10));
        }
    }
    if temperatures.is_empty() {
        println!("No temperature sensor found");
    }
    let fans = sys::acpi_fans().unwrap_or_default();
    for (i, speed) in fans.iter().enumerate() {
        match speed {
            Some(rpm) => println!("Fan {}: {rpm} rpm", i + 1),
            None => println!("Fan {}: speed unavailable", i + 1),
        }
    }
    if fans.is_empty() {
        println!("No fan reported by the firmware");
    }
}

fn power() {
    use anyos_std::println;

    let mut data = [0u8; 40];
    if anyos_std::sys::sysinfo(25, &mut data) != data.len() as u32 {
        println!("CPU power information unavailable");
        anyos_std::process::exit(1);
    }
    let mut words = [0u32; 10];
    for (word, bytes) in words.iter_mut().zip(data.chunks_exact(4)) {
        *word = u32::from_le_bytes(bytes.try_into().unwrap());
    }
    let [user, driver, request, source, load, temp, limited, band, mhz, caps] = words;
    // Processors that keep the clock they are given. An AMD processor may have
    // fewer steps, so its line names only what the policy wants.
    let fixed = matches!(driver, 2 | 3);
    let requested = match request {
        u32::MAX => "none",
        0 if driver == 3 => "low",
        1 if driver == 3 => "normal",
        2 if driver == 3 => "high",
        0 if fixed => "lowest clock",
        1 if fixed => "clock without turbo",
        2 if fixed => "highest clock",
        _ => profile(request),
    };
    let driver = match driver {
        0 => "passive",
        1 => "Intel HWP",
        2 => "Intel legacy",
        3 => "AMD P-state",
        4 => "hypervisor",
        5 => "AMD CPPC",
        _ => "unknown",
    };
    let source = match source {
        1 => "mains",
        2 => "battery",
        _ => "unknown",
    };
    let band = match band {
        0 => "normal",
        1 => "idle",
        2 => "sustained",
        _ => "unknown",
    };
    println!("CPU driver={driver} source={source}");
    println!("User profile={} requested {}={requested}", profile(user), if driver == "AMD P-state" { "policy" } else if fixed { "speed" } else { "profile" });
    println!("Load band={band} software thermal limit={}", limited == 1);
    if load <= 100 {
        println!("Busiest CPU load={load}%");
    } else {
        println!("Busiest CPU load=unavailable");
    }
    if temp as i32 == i32::MIN {
        println!("CPU temperature=unavailable");
    } else {
        println!("CPU temperature={}", Celsius(temp as i32));
    }
    if mhz == 0 {
        println!("CPU 0 APERF/MPERF interval=unavailable");
    } else {
        println!("CPU 0 APERF/MPERF interval={mhz} MHz");
    }
    println!(
        "Capabilities HWP={} CPPC={} APERF/MPERF={} hypervisor={}",
        caps & 1 != 0, caps & 2 != 0, caps & 4 != 0, caps & 8 != 0
    );
}

fn main() {
    let mut args_buf = [0u8; anyos_std::process::ARGS_MAX];
    let raw = anyos_std::process::args(&mut args_buf);
    if raw.contains("--help") {
        anyos_std::println!("sysinfo - Display system information\n\nUsage: sysinfo [--numa | --power | --sensors]");
        return;
    }

    if raw.split_ascii_whitespace().any(|arg| arg == "--power") {
        return power();
    }

    if raw.split_ascii_whitespace().any(|arg| arg == "--sensors") {
        return sensors();
    }

    if raw.contains("--numa") {
        let mut data = [0u8; 8 + 8 * 64 + 64 * 64];
        let len = anyos_std::sys::sysinfo(7, &mut data) as usize;
        let nodes = u32::from_le_bytes(data[..4].try_into().unwrap()) as usize;
        let cpus = u32::from_le_bytes(data[4..8].try_into().unwrap());
        if !(1..=64).contains(&nodes) || len != 8 + 8 * nodes + nodes * nodes {
            anyos_std::println!("NUMA topology unavailable");
            return;
        }
        anyos_std::println!("NUMA nodes={} cpus={}", nodes, cpus);
        for id in 0..nodes {
            let at = 8 + 8 * id;
            let mask = u64::from_le_bytes(data[at..at + 8].try_into().unwrap());
            let row = 8 + 8 * nodes + nodes * id;
            anyos_std::println!("node {} mask={:#018x} distances={:?}", id, mask, &data[row..row+nodes]);
        }
        return;
    }

    anyos_std::i18n::init();
    let t = anyos_std::i18n::t;
    anyos_std::println!("{}", t(".anyOS System Information"));
    anyos_std::println!("========================\n");

    // Time
    let mut time_buf = [0u8; 8];
    if anyos_std::timezone::local_time(&mut time_buf) == 0 {
        let year = time_buf[0] as u16 | ((time_buf[1] as u16) << 8);
        let month = time_buf[2];
        let day = time_buf[3];
        let hour = time_buf[4];
        let min = time_buf[5];
        let sec = time_buf[6];
        anyos_std::println!(
            "{:<11}: {:04}-{:02}-{:02} {:02}:{:02}:{:02}",
            t("Date/Time"),
            year,
            month,
            day,
            hour,
            min,
            sec
        );
    }

    // Uptime
    let ticks = anyos_std::sys::uptime();
    let hz = anyos_std::sys::tick_hz();
    let secs = if hz > 0 { ticks / hz } else { 0 };
    let mins = secs / 60;
    anyos_std::println!(
        "{:<11}: {}m {}s ({} ticks)",
        t("Uptime"),
        mins,
        secs % 60,
        ticks
    );

    // Memory info (cmd=0): u32 words [total, free, heap_used, heap_total,
    // swap_total, swap_free, swap_areas].
    let mut mem_buf = [0u8; 28];
    if anyos_std::sys::sysinfo(0, &mut mem_buf) == 0 {
        let total = u32::from_le_bytes([mem_buf[0], mem_buf[1], mem_buf[2], mem_buf[3]]);
        let free = u32::from_le_bytes([mem_buf[4], mem_buf[5], mem_buf[6], mem_buf[7]]);
        let heap_used = u32::from_le_bytes([mem_buf[8], mem_buf[9], mem_buf[10], mem_buf[11]]);
        let heap_total = u32::from_le_bytes([mem_buf[12], mem_buf[13], mem_buf[14], mem_buf[15]]);
        let swap_total = u32::from_le_bytes([mem_buf[16], mem_buf[17], mem_buf[18], mem_buf[19]]);
        let swap_free = u32::from_le_bytes([mem_buf[20], mem_buf[21], mem_buf[22], mem_buf[23]]);
        let swap_areas = u32::from_le_bytes([mem_buf[24], mem_buf[25], mem_buf[26], mem_buf[27]]);

        let total_kb = total * 4; // 4K per frame
        let free_kb = free * 4;
        let used_kb = total_kb - free_kb;
        let swap_total_kb = swap_total * 4;
        let swap_free_kb = swap_free * 4;
        anyos_std::println!("\n{}:", t("Memory"));
        anyos_std::println!(
            "  {:<9}: {} KiB {}, {} KiB {}, {} KiB {}",
            t("Physical"),
            total_kb,
            t("total"),
            used_kb,
            t("used"),
            free_kb,
            t("free")
        );
        anyos_std::println!(
            "  {:<9}: {} KiB {} / {} KiB {}",
            t("Heap"),
            heap_used / 1024,
            t("used"),
            heap_total / 1024,
            t("total")
        );
        anyos_std::println!(
            "  {:<9}: {} KiB {}, {} KiB {}, {} {}",
            "Swap",
            swap_total_kb,
            t("total"),
            swap_free_kb,
            t("free"),
            swap_areas,
            "areas"
        );
    }

    anyos_std::println!("\n{:<11}: {}", t("CPUs"), anyos_std::sys::cpu_count());

    // Thread info (cmd=1): 80-byte entries
    if let Some(thread_buf) = anyos_std::sys::threads() {
        let count = thread_buf.len() / 80;
        anyos_std::println!("\n{} ({}):", t("Threads"), count);
        anyos_std::println!(
            "  {:<6} {:<6} {:<10} {}",
            "TID",
            t("Prio"),
            t("State"),
            t("Name")
        );
        anyos_std::println!("  {}", "--------------------------------------");

        for entry in thread_buf.chunks_exact(80) {
            let tid = u32::from_le_bytes([entry[0], entry[1], entry[2], entry[3]]);
            let prio = entry[4];
            let state = entry[5];
            let name_bytes = &entry[8..32];
            let name_len = name_bytes.iter().position(|&b| b == 0).unwrap_or(24);
            let name = core::str::from_utf8(&name_bytes[..name_len]).unwrap_or("???");

            let state_str = match state {
                0 => t("Ready"),
                1 => t("Running"),
                2 => t("Blocked"),
                3 => t("Dead"),
                _ => t("Unknown"),
            };

            anyos_std::println!("  {:<6} {:<6} {:<10} {}", tid, prio, state_str, name);
        }
        if count as usize > thread_buf.len() / 80 {
            anyos_std::println!("  ... (+{})", count as usize - thread_buf.len() / 80);
        }
    }

    anyos_std::println!("\nPID        : {}", anyos_std::process::getpid());
}
