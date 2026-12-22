#![no_std]
#![no_main]

anyos_std::entry!(main);

use anyos_std::format;
use anyos_std::{net, process, sys};

fn main() -> u32 {
    let mut args_buf = [0u8; 256];
    let raw = process::args(&mut args_buf);
    let args = anyos_std::args::parse(raw, b"");

    if args.pos_count == 0 || raw.contains("--help") {
        print_usage();
        return if raw.contains("--help") { 0 } else { 1 };
    }

    if args.positional[0] == "firmware" {
        return cmd_firmware();
    }
    if args.positional[0] == "selftest" {
        for case in libwifi::selftest::CASES {
            if let Err(stage) = libwifi::selftest::run(case) {
                anyos_std::println!("FAIL {} ({})", case, stage);
                return 1;
            }
            anyos_std::println!("PASS {}", case);
        }
        sys::con_write("8 offline WLAN protocol tests passed. No radio used.\n");
        return 0;
    }
    if args.positional[0] == "status" {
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
        sys::con_write(if net::wifi_detected() {
            "wifi: adapter detected, radio driver not operational\n"
        } else {
            "wifi: no supported WiFi hardware detected\n"
        });
        return 1;
    }
    match args.positional[0] {
        "scan" => cmd_scan(),
        "status" => cmd_status(),
        "connect" => cmd_connect(&args),
        "disconnect" => cmd_disconnect(),
        _ => {
            sys::con_write("wifi: unknown command\n");
            print_usage();
            1
        }
    }
}

fn print_usage() {
    sys::con_write("usage: wifi <command> [args]\n");
    sys::con_write("\n");
    sys::con_write("commands:\n");
    sys::con_write("  firmware          Inspect installed Intel firmware files offline\n");
    sys::con_write("  selftest          Offline WPA, WPA2, WPA3 and PMF checks\n");
    sys::con_write("  scan              Scan for available networks\n");
    sys::con_write("  status            Show current connection status\n");
    sys::con_write("  connect <ssid> [password]  Connect to a network\n");
    sys::con_write("  disconnect        Disconnect from current network\n");
}

fn print_realtek_status() {
    let mut buffer = [0; 192];
    if let Some(message) = net::wifi_realtek_diagnostic(&mut buffer) {
        anyos_std::println!("{}", message);
    }
}

fn cmd_scan() -> u32 {
    sys::con_write("Scanning for networks...\n");
    if !net::wifi_scan() {
        sys::con_write("wifi: scan unavailable or busy\n");
        return 1;
    }
    for _ in 0..100 {
        if !matches!(net::wifi_state(), net::WifiState::Scanning) {
            break;
        }
        process::sleep(50);
    }
    if matches!(net::wifi_state(), net::WifiState::Scanning) {
        sys::con_write("wifi: scan timed out\n");
        return 1;
    }

    if !net::wifi_available() {
        print_realtek_status();
        sys::con_write("wifi: radio stopped during scan\n");
        return 1;
    }
    let results = net::wifi_scan_results(64);
    if results.is_empty() {
        sys::con_write("No networks found.\n");
        return 0;
    }

    sys::con_write("BSSID              SSID                             Ch  RSSI  Security\n");
    sys::con_write("─────────────────────────────────────────────────────────────────────\n");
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
        sys::con_write(&line);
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
    sys::con_write(&line);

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
        sys::con_write(&ssid_line);
        sys::con_write(&bssid_line);
        sys::con_write(&ch_line);
    }
    0
}

fn cmd_connect(args: &anyos_std::args::ParsedArgs) -> u32 {
    if args.pos_count < 2 {
        sys::con_write("wifi connect: missing SSID\n");
        sys::con_write("usage: wifi connect <ssid> [password]\n");
        return 1;
    }
    let ssid = args.positional[1];
    let password = if args.pos_count >= 3 {
        args.positional[2]
    } else {
        ""
    };

    let ssid_line = format!("Connecting to \"{}\"...\n", ssid);
    sys::con_write(&ssid_line);

    let rc = net::wifi_connect(ssid, password);
    if rc == u32::MAX {
        sys::con_write("wifi connect: invalid profile or unsupported by radio\n");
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
                sys::con_write("Connected.\n");
                return 0;
            }
            net::WifiState::Disconnected => {
                sys::con_write("wifi connect: connection failed.\n");
                return 1;
            }
            net::WifiState::Scanning => {
                if ticks % 2000 == 0 {
                    sys::con_write("  Scanning...\n");
                }
            }
            net::WifiState::Associating => {
                if ticks % 2000 == 0 {
                    sys::con_write("  Associating...\n");
                }
            }
            net::WifiState::Authenticating => {
                if ticks % 2000 == 0 {
                    sys::con_write("  WPA2 handshake...\n");
                }
            }
        }

        if ticks >= 30_000 {
            sys::con_write("wifi connect: timed out.\n");
            return 1;
        }
    }
}

fn cmd_disconnect() -> u32 {
    net::wifi_disconnect();
    sys::con_write("Disconnected.\n");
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
    sys::con_write("Intel firmware structure only. Radio and signatures unchecked.\n");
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
