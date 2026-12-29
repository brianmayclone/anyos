#![no_std]
#![no_main]

use anyos_std::net;
use anyos_std::println;

anyos_std::entry!(main);

/// Read interface configs from the kernel and configure the network accordingly.
/// For each interface: DHCP runs discovery, static applies the saved addresses.
fn main() {
    let mut args_buf = [0u8; anyos_std::process::ARGS_MAX];
    let raw = anyos_std::process::args(&mut args_buf);
    if raw.contains("--help") {
        anyos_std::println!("dhcp - Run DHCP configuration\n\nUsage: dhcp [adapter]");
        return;
    }

    if let Some(name) = raw.split_ascii_whitespace().find(|w| *w != "dhcp") {
        let Some(a) = net::adapters().into_iter().find(|a| a.name == name) else {
            println!("dhcp: no adapter {}", name);
            anyos_std::process::exit(1);
        };
        let mut lease = [0u8; 16];
        if net::dhcp_for_generation(a.generation, &mut lease) != 0 {
            println!("dhcp: {} got no lease", name);
            anyos_std::process::exit(1);
        }
        println!("{}: {}.{}.{}.{}", name, lease[0], lease[1], lease[2], lease[3]);
        return;
    }

    let mut iface_buf = [0u8; 1024];
    let count = net::get_interfaces(&mut iface_buf);

    if count == 0 || count == u32::MAX {
        // No interfaces file or empty — fall back to plain DHCP
        run_dhcp();
        return;
    }

    for i in 0..count as usize {
        let off = i * 128;
        let method = iface_buf[off];
        let name_len = (iface_buf[off + 1] as usize).min(16);
        let name = core::str::from_utf8(&iface_buf[off + 2..off + 2 + name_len]).unwrap_or("?");

        match method {
            0 => {
                // DHCP
                println!("NET: {} — DHCP discovery...", name);
                run_dhcp();
            }
            2 => {
                // Loopback — skip (no config action needed)
                println!("NET: {} — loopback (127.0.0.1)", name);
            }
            1 => {
                // Static
                let ip = &iface_buf[off + 18..off + 22];
                let mask = &iface_buf[off + 22..off + 26];
                let gw = &iface_buf[off + 26..off + 30];
                let dns = &iface_buf[off + 30..off + 34];

                println!("NET: {} — static configuration", name);

                // Apply via set_config syscall
                let mut cfg = [0u8; 16];
                cfg[0..4].copy_from_slice(ip);
                cfg[4..8].copy_from_slice(mask);
                cfg[8..12].copy_from_slice(gw);
                cfg[12..16].copy_from_slice(dns);
                net::set_config(&cfg);

                println!("  IP Address : {}.{}.{}.{}", ip[0], ip[1], ip[2], ip[3]);
                println!(
                    "  Subnet Mask: {}.{}.{}.{}",
                    mask[0], mask[1], mask[2], mask[3]
                );
                println!("  Gateway    : {}.{}.{}.{}", gw[0], gw[1], gw[2], gw[3]);
                println!("  DNS Server : {}.{}.{}.{}", dns[0], dns[1], dns[2], dns[3]);
            }
            _ => {
                println!("NET: {} — unknown method {}, skipping", name, method);
            }
        }
    }
}

/// Run DHCP discovery and print the result.
fn run_dhcp() {
    let mut result = [0u8; 16];
    let ret = net::dhcp(&mut result);

    if ret != 0 {
        let reason = match ret {
            1 => "no network interface card detected",
            2 => "network interface is disabled",
            3 => "no response from DHCP server (DISCOVER timed out) -- check that a DHCP server is reachable on the LAN",
            4 => "DHCP server did not confirm lease (no ACK after REQUEST)",
            _ => "it needs the rights of an administrator, or the adapter changed meanwhile",
        };
        println!("DHCP: Failed -- {}", reason);
        return;
    }

    let ip = &result[0..4];
    let mask = &result[4..8];
    let gw = &result[8..12];
    let dns = &result[12..16];

    println!("DHCP: Configuration received:");
    println!("  IP Address : {}.{}.{}.{}", ip[0], ip[1], ip[2], ip[3]);
    println!(
        "  Subnet Mask: {}.{}.{}.{}",
        mask[0], mask[1], mask[2], mask[3]
    );
    println!("  Gateway    : {}.{}.{}.{}", gw[0], gw[1], gw[2], gw[3]);
    println!("  DNS Server : {}.{}.{}.{}", dns[0], dns[1], dns[2], dns[3]);
}
