#![no_std]
#![no_main]

mod inspect;
mod state;
mod ui;
mod worker;

use anyos_std::println;

anyos_std::entry!(main);

fn main() {
    let mut buffer = [0u8; anyos_std::process::ARGS_MAX];
    let args = anyos_std::process::args(&mut buffer).trim();
    // Older compositors can still send this request during a staged upgrade.
    if args == "--welcome" {
        println!("lxemanager: ignored legacy welcome request");
        return;
    }
    if !libanyui_client::init() {
        println!("lxemanager: failed to load libanyui.so");
        return;
    }
    anyos_std::i18n::init();
    // LXE Shell already explained the installation and asked.
    ui::build(inspect::inspect(), args == "--install");
    libanyui_client::run();
}
