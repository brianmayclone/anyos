//! Apply the static network configuration staged in the private test overlay.
#![no_std]
#![no_main]

anyos_std::entry!(main);

fn main() {
    let mut interfaces = [0u8; 1024];
    let count = anyos_std::net::get_interfaces(&mut interfaces);
    if count == 0 || count > 8 {
        anyos_std::println!("SONAR_REFERENCE_SETUP_FAIL invalid interface count");
        return;
    }
    let mut config = [0u8; 1028];
    config[..4].copy_from_slice(&count.to_le_bytes());
    let size = count as usize * 128;
    config[4..4 + size].copy_from_slice(&interfaces[..size]);
    if anyos_std::net::set_interfaces(&config[..4 + size]) != 0 {
        anyos_std::println!("SONAR_REFERENCE_SETUP_FAIL could not apply static configuration");
        return;
    }
    anyos_std::println!("SONAR_REFERENCE_SETUP_OK");
}
