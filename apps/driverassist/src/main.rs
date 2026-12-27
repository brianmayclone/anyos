//! Remote Driver Assistance: the tester types the number of a ticket, agrees
//! and then only watches. See `docs/remote-driver-assistance.md`.
#![no_std]
#![no_main]

mod facts;
mod lock;
mod relay;
mod state;
mod visit;
mod window;

anyos_std::entry!(main);

pub fn t(en: &'static str, german: &'static str) -> &'static str {
    anyos_std::i18n::either(en, german)
}

fn main() {
    if !libanyui_client::init() {
        return;
    }
    anyos_std::i18n::init();
    window::open();
    libanyui_client::run();
    // The other side is told, but nobody has to wait for it long.
    state::end();
    for _ in 0..40 {
        if !state::working() {
            break;
        }
        anyos_std::process::sleep(50);
    }
}
