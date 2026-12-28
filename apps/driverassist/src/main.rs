//! Remote Driver Assistance: the tester types the number of a ticket, agrees
//! and then only watches. See `docs/remote-driver-assistance.md`.
#![no_std]
#![no_main]

mod drivers;
mod facts;
mod kept;
mod lock;
mod relay;
mod state;
mod visit;
mod wifi;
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
    // Only the kernel gives this account, see `anyos_std::driver_visit`.
    let mut args = [0; 64];
    if anyos_std::process::args(&mut args).split_ascii_whitespace().any(|w| w == "visit") {
        state::set_own_session();
        visit::go_on();
    }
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
    if state::own_session() {
        // The sign-in follows.
        anyos_std::driver_visit::end();
    }
}
