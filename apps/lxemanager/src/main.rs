#![no_std]
#![no_main]

mod inspect;
mod state;
mod ui;
mod worker;

use anyos_std::println;

anyos_std::entry!(main);

fn main() {
    // Older compositors can still send this request during a staged upgrade.
    if anyos_std::process::args(&mut [0u8; 256]).trim() == "--welcome" {
        println!("lxemanager: ignored legacy welcome request");
        return;
    }
    if !libanyui_client::init() {
        println!("lxemanager: failed to load libanyui.so");
        return;
    }
    anyos_std::i18n::init();
    ui::build(inspect::inspect());
    libanyui_client::run();
}
