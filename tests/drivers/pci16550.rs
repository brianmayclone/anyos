//! Exercise the real DevFS -> HAL -> external driver path after installation.
#![no_std]
#![no_main]

use anyos_std::{fs, println, process, sys};
anyos_std::entry!(main);

#[path = "../../apps/devicemanager/src/drivers.rs"]
mod drivers;
#[path = "../../apps/devicemanager/src/model.rs"]
mod model;

fn t(en: &'static str, _: &'static str) -> &'static str {
    en
}

static RESULT: core::sync::atomic::AtomicI32 = core::sync::atomic::AtomicI32::new(-1);
fn activate() {
    RESULT.store(
        sys::activate_pci_driver([0x1b36, 2], None),
        core::sync::atomic::Ordering::Release,
    );
}

fn folder() {
    let list = sys::pci_devices().unwrap();
    for product in 2u16..=4 {
        let p = list
            .iter()
            .find(|p| p.vendor == 0x1b36 && p.product == product)
            .unwrap();
        let id = [p.vendor, p.product];
        let hw = model::Hardware::Pci {
            location: [p.bus, p.device, p.function],
            id,
            class: p.class,
        };
        assert_eq!(p.binding, 2);
        let path = alloc::format!("/PCI16550-1b36-{product:04x}.ddv");
        let bundle = drivers::Bundle::load(&path, hw).unwrap();
        bundle.apply(hw, false).unwrap();
        let manifest = alloc::format!("{}/Info.conf", drivers::path(hw).unwrap());
        let original = fs::read_to_vec(&manifest).unwrap();
        let mut modified = original.clone();
        modified.extend_from_slice(b"# changed after validation\n");
        fs::write_bytes(&manifest, &modified).unwrap();
        assert_eq!(sys::activate_pci_driver(id, None), -13);
        let mut reboot = original.clone();
        let flag = reboot.windows(6).position(|w| w == b"live=1").unwrap();
        reboot[flag + 5] = b'0';
        fs::write_bytes(&manifest, &reboot).unwrap();
        assert_eq!(sys::activate_pci_driver(id, None), -95);
        fs::write_bytes(&manifest, &original).unwrap();
        // Bad signature must never fall back to a valid local approval.
        assert_eq!(
            sys::activate_pci_driver(id, Some((b"invalid", &[0; 384]))),
            -13
        );
        if product == 2 {
            let other = process::Thread::spawn(activate, "activation").unwrap();
            let first = sys::activate_pci_driver(id, None);
            other.join();
            let second = RESULT.load(core::sync::atomic::Ordering::Acquire);
            assert!(matches!((first, second), (0, -16) | (-16, 0)));
        } else {
            assert_eq!(drivers::activate(hw, None), "DRIVER ACTIVE");
        }
        assert_eq!(sys::activate_pci_driver(id, None), -16);
        assert!(bundle.apply(hw, false).is_err());
    }
    println!("PCI_FOLDER_OK");
}

fn main() {
    match process::args(&mut [0; 64]) {
        "folder" => return folder(),
        "restricted" => {
            assert_ne!(process::getuid(), 0);
            assert_eq!(sys::activate_pci_driver([0x1b36, 2], None), -13);
            println!("PCI_RESTRICTED_OK");
            return;
        }
        _ => {}
    }
    let list = sys::pci_devices().unwrap();
    for product in 2u16..=4 {
        let d = list
            .iter()
            .find(|p| p.vendor == 0x1b36 && p.product == product)
            .unwrap();
        println!(
            "PCI UART {} driver={} path={} class={:?}",
            product, d.driver, d.path, d.class
        );
        assert!(d.path.starts_with("/dev/char"));
        assert_eq!(d.driver, "PCI 16550A Serial");
        let fd = fs::open(&d.path, 0);
        assert_ne!(fd, u32::MAX);
        let ports = 1 << (product - 2);
        let start = ports - 1;
        let width = if ports == 1 { 1 } else { 2 };
        let mut received = [0; 4];
        let mut data = [0; 64];
        for _ in 0..200 {
            let n = fs::read(fd, &mut data) as usize;
            assert!(n <= data.len() && n % width == 0);
            for item in data[..n].chunks_exact(width) {
                let port = if width == 1 { 0 } else { item[0] as usize };
                assert!(port < ports);
                let expected = [0, (start + port) as u8, 0xff, b'!', b'?'];
                assert_eq!(item[width - 1], expected[received[port]]);
                received[port] += 1;
            }
            if received[..ports].iter().all(|n| *n == 5) {
                break;
            }
            process::sleep(5);
        }
        fs::close(fd);
        println!("UART received {:?}", received);
        assert!(received[..ports].iter().all(|n| *n == 5));
        let fd = fs::open(&d.path, fs::O_WRITE);
        assert_ne!(fd, u32::MAX);
        if width == 2 {
            assert_eq!(fs::write(fd, &[ports as u8, 1]), u32::MAX);
        }
        for port in 0..ports {
            for byte in [b'O', b'K', 0xff, 0, (start + port) as u8] {
                let record = [port as u8, byte];
                let mut sent = false;
                for _ in 0..50 {
                    let n = fs::write(fd, &record[2 - width..]);
                    if n as usize == width {
                        sent = true;
                        break;
                    }
                    assert_eq!(n, 0);
                    process::sleep(5);
                }
                assert!(sent);
            }
        }
        fs::close(fd);
    }
    println!("PCI_UART_OK");
}
