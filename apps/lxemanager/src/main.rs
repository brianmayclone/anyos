#![no_std]
#![no_main]

mod inspect;
mod state;
mod ui;
mod worker;

use anyos_std::{println, process};
use inspect::Installation;

anyos_std::entry!(main);

fn main() {
    let welcome = process::args(&mut [0u8; 256]).trim() == "--welcome";
    let installation = inspect::inspect();
    if welcome {
        // Only the compositor sends this request at the first saved login.
        // Never show it over an existing Linux environment or on a replay.
        let profile = libconf_schema::profile("lxemanager");
        if installation != Installation::Empty
            || profile.register().is_err()
            || profile.read_string("lxe_welcome").is_some()
        {
            return;
        }
    }
    if !libanyui_client::init() {
        println!("lxemanager: failed to load libanyui.so");
        return;
    }
    anyos_std::i18n::init();
    if welcome && !remember("offered") {
        println!("lxemanager: could not record first launch");
        return;
    }
    ui::build(installation, welcome);
    libanyui_client::run();
}

fn remember(choice: &str) -> bool {
    let profile = libconf_schema::profile("lxemanager");
    profile.write_string("lxe_welcome", choice).is_ok()
        && profile.read_string("lxe_welcome").as_deref() == Some(choice)
}
