#![no_std]
#![no_main]

anyos_std::entry!(main);

use anyos_std::format;
use anyos_std::{net, process};

fn main() -> u32 {
    let mut args_buf = [0u8; anyos_std::process::ARGS_MAX];
    let raw = process::args(&mut args_buf);
    // An SSID or passphrase can start with '-' or contain '--help'.
    let args = anyos_std::args::tokenize(raw);

    if args.is_empty() || args[0] == "--help" {
        print_usage();
        return if !args.is_empty() { 0 } else { 1 };
    }

    if args[0].as_str() == "firmware" {
        return cmd_firmware();
    }
    if args[0].as_str() == "selftest" {
        for case in libwifi::selftest::CASES {
            if let Err(stage) = libwifi::selftest::run(case) {
                anyos_std::println!("FAIL {} ({})", case, stage);
                return 1;
            }
            anyos_std::println!("PASS {}", case);
        }
        show("8 offline WLAN protocol tests passed. No radio used.\n");
        return 0;
    }
    if args[0].as_str() == "status" {
        print_realtek_status();
        if let Some(reason) = net::wifi_ax201_reason(&mut [0; 192]) {
            anyos_std::println!("Intel WLAN: {}", reason);
        }
        for index in 0..8 {
            let Some((model, checked, blocked, phase, beacons)) = net::wifi_intel_status(index) else { break; };
            anyos_std::println!("Intel {}{}  firmware: {}  hardware switch: {}",
                if model == 9260 { "AC " } else { "AX" }, model,
                if checked { "package verified" } else { "not verified" },
                match blocked { Some(true) => "blocked", Some(false) => "unblocked", None => "unknown" });
            if matches!(model, 200 | 201 | 210 | 211) {
                let reason = match phase {
                    0 if !checked => "firmware unavailable or validation failed",
                    0 => "off (UEFI menu: Intel Wi-Fi client test)",
                    1 => "hardware preflight blocked",
                    2 => "firmware ALIVE failed",
                    3 => "initialization or NVM failed",
                    4 => "NVM read, scan pending",
                    5 => "passive scan failed",
                    6 => "firmware running, first scan complete",
                    _ => "unknown phase",
                };
                anyos_std::println!("Radio startup {}: {}", phase, reason);
                if phase == 6 {
                    anyos_std::println!("Initial beacons: {}{}", beacons, if beacons == 511 { "+" } else { "" });
                }
            }
        }
    }
    if !net::wifi_available() {
        show(if net::wifi_detected() {
            "wifi: adapter detected, radio driver not operational\n"
        } else {
            "wifi: no supported WiFi hardware detected\n"
        });
        return 1;
    }
    match args[0].as_str() {
        "scan" => cmd_scan(),
        "status" => cmd_status(),
        "connect" => cmd_connect(&args[1..]),
        "disconnect" => cmd_disconnect(),
        _ => {
            show("wifi: unknown command\n");
            print_usage();
            1
        }
    }
}

fn print_usage() {
    show("usage: wifi <command> [args]\n");
    show("\n");
    show("commands:\n");
    show("  firmware          Inspect installed Intel firmware files offline\n");
    show("  selftest          Offline WPA, WPA2, WPA3 and PMF checks\n");
    show("  scan              Scan for available networks\n");
    show("  status            Show current connection status\n");
    show("  connect <ssid> [password]  Connect to a network\n");
    show("  disconnect        Disconnect from current network\n");
}

/// Standard output, so that terminals, pipes and scripts receive it.
fn show(text: &str) {
    anyos_std::print!("{}", text);
}

fn print_realtek_status() {
    let mut buffer = [0; 192];
    if let Some(message) = net::wifi_realtek_diagnostic(&mut buffer) {
        anyos_std::println!("{}", message);
    }
}

fn cmd_scan() -> u32 {
    show("Scanning for networks...\n");
    if !net::wifi_scan() {
        show("wifi: scan unavailable or busy\n");
        return 1;
    }
    for _ in 0..100 {
        if !matches!(net::wifi_state(), net::WifiState::Scanning) {
            break;
        }
        process::sleep(50);
    }
    if matches!(net::wifi_state(), net::WifiState::Scanning) {
        show("wifi: scan timed out\n");
        return 1;
    }

    if !net::wifi_available() {
        print_realtek_status();
        show("wifi: radio stopped during scan\n");
        return 1;
    }
    let results = net::wifi_scan_results(64);
    if results.is_empty() {
        show("No networks found.\n");
        return 0;
    }

    show("BSSID              SSID                             Ch  RSSI  Security\n");
    show("─────────────────────────────────────────────────────────────────────\n");
    for bss in &results {
        let ssid_str = core::str::from_utf8(&bss.ssid[..bss.ssid_len]).unwrap_or("(invalid)");
        let security = bss.security.label();
        let signal = if bss.rssi == i8::MIN { format!("--") } else { format!("{}", bss.rssi) };
        let line = format!(
            "{:02x}:{:02x}:{:02x}:{:02x}:{:02x}:{:02x}  {:<32} {:>3}  {:>4}  {}\n",
            bss.bssid[0],
            bss.bssid[1],
            bss.bssid[2],
            bss.bssid[3],
            bss.bssid[4],
            bss.bssid[5],
            ssid_str,
            bss.channel,
            signal,
            security,
        );
        show(&line);
    }
    0
}

fn cmd_status() -> u32 {
    let status = net::wifi_status();
    let state_str = match status.state {
        net::WifiState::Disconnected => "Disconnected",
        net::WifiState::Scanning => "Scanning",
        net::WifiState::Associating => "Associating",
        net::WifiState::Authenticating => "Authenticating",
        net::WifiState::Connected => "Connected",
    };
    let line = format!("State: {}\n", state_str);
    show(&line);

    if status.connected {
        let ssid_str = core::str::from_utf8(&status.ssid[..status.ssid_len]).unwrap_or("(invalid)");
        let ssid_line = format!("SSID:  {}\n", ssid_str);
        let bssid_line = format!(
            "BSSID: {:02x}:{:02x}:{:02x}:{:02x}:{:02x}:{:02x}\n",
            status.bssid[0],
            status.bssid[1],
            status.bssid[2],
            status.bssid[3],
            status.bssid[4],
            status.bssid[5],
        );
        let ch_line = format!("Ch:    {}\n", status.channel);
        show(&ssid_line);
        show(&bssid_line);
        show(&ch_line);
    }
    0
}

fn cmd_connect(args: &[anyos_std::String]) -> u32 {
    let args = if args.first().is_some_and(|s| s == "--") { &args[1..] } else { args };
    if !(1..=2).contains(&args.len()) {
        show("usage: wifi connect <ssid> [password]\n");
        return 1;
    }
    let ssid = args[0].as_str();
    let password = args.get(1).map_or("", |s| s.as_str());

    show("Connecting...\n");

    // A scan in the background keeps the radio busy for a few seconds.
    for _ in 0..60 {
        if !matches!(net::wifi_state(), net::WifiState::Scanning) {
            break;
        }
        process::sleep(100);
    }
    if !matches!(net::wifi_state(), net::WifiState::Disconnected) {
        show("wifi connect: radio busy or already connected. Check wifi status.\n");
        return 1;
    }
    let networks = net::wifi_scan_results(libwifi::SCAN_LIMIT);
    let mut matches = networks.iter().filter(|b| b.ssid.get(..b.ssid_len) == Some(ssid.as_bytes()));
    let Ok(selected) = libwifi::select_station(matches.clone().map(|b| (b.security, b.rssi))) else {
        show("wifi connect: multiple security profiles. Select one in the Wi-Fi menu.\n");
        return 1;
    };
    let Some(ap) = selected.and_then(|i| matches.nth(i)) else {
        show("wifi connect: network not found. Run wifi scan first.\n");
        return 1;
    };
    if !ap.security.station_profile() || !net::wifi_supports(ap.security) {
        anyos_std::println!("wifi connect: {} unavailable on this adapter", ap.security.label());
        return 1;
    }
    if !ap.security.accepts(password.as_bytes()) {
        anyos_std::println!("wifi connect: check password format for {}", ap.security.label());
        return 1;
    }
    if !net::wifi_join(ap, password.as_bytes()) {
        show("wifi connect: request rejected. Check wifi status and scan again.\n");
        return 1;
    }

    // Poll state until connected or failed (max 30 seconds)
    let mut ticks = 0u32;
    loop {
        process::sleep(500);
        ticks += 500;

        let state = net::wifi_state();
        match state {
            net::WifiState::Connected => {
                show("Connected.\n");
                return 0;
            }
            net::WifiState::Disconnected => {
                show("wifi connect: connection failed.\n");
                return 1;
            }
            net::WifiState::Scanning => {
                if ticks % 2000 == 0 {
                    show("  Scanning...\n");
                }
            }
            net::WifiState::Associating => {
                if ticks % 2000 == 0 {
                    show("  Associating...\n");
                }
            }
            net::WifiState::Authenticating => {
                if ticks % 2000 == 0 {
                    show("  Authenticating...\n");
                }
            }
        }

        if ticks >= 30_000 {
            show("wifi connect: timed out.\n");
            return 1;
        }
    }
}

fn cmd_disconnect() -> u32 {
    net::wifi_disconnect();
    show("Disconnected.\n");
    0
}

fn read_firmware(path: &str, api: u32) -> Result<libwifi::iwl_firmware::Image, &'static str> {
    use anyos_std::fs::{File, Read};
    let mut file = File::open(path).map_err(|_| "missing or unreadable")?;
    let len = file.metadata().map_err(|_| "stat failed")?[1] as usize;
    if !(88..=4 * 1024 * 1024).contains(&len) {
        return Err("invalid size");
    }
    let mut buf = anyos_std::Vec::new();
    buf.resize(len, 0u8);
    let mut pos = 0;
    while pos < len {
        let n = file.read(&mut buf[pos..]).map_err(|_| "read failed")?;
        if n == 0 {
            return Err("short read");
        }
        pos += n;
    }
    libwifi::iwl_firmware::inspect(&buf, api)
}

fn cmd_firmware() -> u32 {
    let mut status = 0;
    show("Intel firmware structure only. Radio and signatures unchecked.\n");
    for (name, api) in libwifi::iwl_firmware::FILES {
        match read_firmware(&format!("/System/Drivers/wifi/{}", name), api) {
            Ok(img) => anyos_std::println!(
                "{} API {} CPU sections {}/{} paging {}",
                name,
                api,
                img.cpu_sections[0],
                img.cpu_sections[1],
                img.paging_sections
            ),
            Err(err) => {
                anyos_std::println!("{}: {}", name, err);
                status = 1;
            }
        }
    }
    status
}
