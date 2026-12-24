#![no_std]
#![no_main]

anyos_std::entry!(main);

fn driver_type_str(t: u8) -> &'static str {
    match t {
        0 => "Block",
        1 => "Char",
        2 => "Network",
        3 => "Display",
        4 => "Input",
        5 => "Audio",
        6 => "Output",
        7 => "Sensor",
        8 => "Monitor",
        9 => "Bus",
        _ => "Unknown",
    }
}

fn main() {
    let mut args_buf = [0u8; anyos_std::process::ARGS_MAX];
    let raw = anyos_std::process::args(&mut args_buf);
    if raw.contains("--help") {
        anyos_std::println!("devlist - List system devices\n\nUsage: devlist [--bluetooth]");
        return;
    }
    if raw.split_whitespace().any(|arg| arg == "--bluetooth") {
        use anyos_std::sys::BluetoothStatus;
        let state = match anyos_std::sys::bluetooth_status() {
            Some(BluetoothStatus::Detached) => "no supported adapter attached",
            Some(BluetoothStatus::Resetting) => "resetting",
            Some(BluetoothStatus::ReadingAddress) => "reading local address",
            Some(BluetoothStatus::Ready) => "ready",
            Some(BluetoothStatus::StartingInquiry) => "starting inquiry",
            Some(BluetoothStatus::Inquiring) => "inquiring",
            Some(BluetoothStatus::Cancelling) => "cancelling inquiry",
            Some(BluetoothStatus::Failed) => "controller failed",
            Some(BluetoothStatus::InquiryFailed) => "inquiry failed",
            None => "status unavailable",
        };
        anyos_std::println!("Bluetooth HCI: {}", state);
        if let Some(rows) = anyos_std::sys::usb_interfaces_with_details() {
            let hci = rows.iter().any(|row| row.class == [0xe0, 1, 1]);
            if !hci {
                anyos_std::println!("No standard USB Bluetooth interface found.");
            }
            for row in rows {
                let label = match row.class {
                    [0xe0, 1, 1] => "HCI class",
                    [0xff, _, _] if !hci && row.binding != 1 => "Vendor specific (unidentified)",
                    _ => continue,
                };
                let binding = match row.binding {
                    1 => "bound",
                    2 => "unbound",
                    3 => "failed",
                    _ => "idle or pending",
                };
                anyos_std::println!(
                    "USB {:04x}:{:04x} interface {} {}: {}",
                    row.vendor,
                    row.product,
                    row.interface,
                    label,
                    binding
                );
                if let Some(info) = row.details {
                    let host = match row.controller {
                        1 => "UHCI",
                        2 => "EHCI",
                        3 => "xHCI",
                        4 => "OHCI",
                        _ => "USB",
                    };
                    anyos_std::println!(
                        "  {} port {}, revision {:04x}, class {:02x}/{:02x}/{:02x}",
                        host,
                        row.port,
                        info.device_revision,
                        row.class[0],
                        row.class[1],
                        row.class[2]
                    );
                    for ep in info.endpoint_descriptors {
                        anyos_std::println!(
                            "  EP {:02x} attr {:02x} max {} interval {}",
                            ep.address,
                            ep.attributes,
                            ep.max_packet_size,
                            ep.interval
                        );
                    }
                }
            }
        }
        return;
    }

    let mut buf = [0u8; 64 * 32]; // up to 32 devices
    let count = anyos_std::sys::devlist(&mut buf);

    if count == 0 {
        anyos_std::println!("No devices registered.");
        return;
    }

    anyos_std::println!("{:<32} {:<24} {}", "Path", "Driver", "Type");
    anyos_std::println!(
        "{}",
        "--------------------------------------------------------------"
    );

    for i in 0..count as usize {
        if (i + 1) * 64 > buf.len() {
            break;
        }
        let entry = &buf[i * 64..(i + 1) * 64];

        // Path [0..32]
        let path_bytes = &entry[0..32];
        let path_len = path_bytes.iter().position(|&b| b == 0).unwrap_or(32);
        let path = core::str::from_utf8(&path_bytes[..path_len]).unwrap_or("???");

        // Driver name [32..56]
        let name_bytes = &entry[32..56];
        let name_len = name_bytes.iter().position(|&b| b == 0).unwrap_or(24);
        let name = core::str::from_utf8(&name_bytes[..name_len]).unwrap_or("???");

        // Driver type [56]
        let dtype = entry[56];

        anyos_std::println!("{:<32} {:<24} {}", path, name, driver_type_str(dtype));
    }

    anyos_std::println!("\nTotal: {} device(s)", count);
}
