//! Exercise the real DevFS -> HAL -> external driver path after installation.
#![no_std]
#![no_main]

use anyos_std::{fs, println, process, sys};
anyos_std::entry!(main);

fn main() {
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
