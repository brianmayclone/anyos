//! Opens a Terminal window with the Linux shell, or explains how to get Linux.
#![no_std]
#![no_main]

use anyos_std::process;
use libanyui_client as anyui;
use liblxecore::config::LxeConfig;
use liblxecore::readiness::{shell_availability, LxeShellAvailability};

mod setup;

anyos_std::entry!(main);

const TERMINAL: &str = "/Applications/Terminal.app";

fn main() {
    let availability = shell_availability(&LxeConfig::load());
    if matches!(availability, LxeShellAvailability::Ready { .. }) {
        if process::launch_app(TERMINAL, "Terminal --run lxe shell") == u32::MAX {
            anyos_std::println!("lxeshell: could not open Terminal");
            process::exit(1);
        }
        return;
    }
    if !anyui::init() {
        anyos_std::println!("lxeshell: failed to load libanyui.so");
        return;
    }
    anyos_std::i18n::init();
    let win = anyui::Window::new(anyos_std::i18n::t("Linux Shell"), -1, -1, 900, 640);
    win.set_min_size(320, 200);
    setup::offer(&win, &availability);
    anyui::run();
}
