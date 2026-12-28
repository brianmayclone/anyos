//! Servers and guests that this machine starts beside the game.

use super::FORGER;

/// A server and another guest on this machine, to play with both.
pub fn company(alone: bool) {
    crate::net::keys::keep("server.conf", "title = Runas Welt\nworld = Test\nsurvival = no\npassword = Eikdal1903\ninternet = yes\ngreeting = Willkommen in Eikdal!\nwait = 5\ntries = 2\n");
    anyos_std::process::spawn_here(FORGER, "Forger --server");
    anyos_std::process::sleep(2500);
    if alone {
        for order in ["--after=22 --tell=who", "--after=24 --tell=say Gleich ist Schluss", "--after=34 --tell=stop"] {
            anyos_std::process::spawn_here(FORGER, &alloc::format!("Forger {}", order));
        }
        return;
    }
    // Somebody who does not know the password stays outside.
    anyos_std::process::spawn_here(FORGER, "Forger --join=127.0.0.1 --password=falsch");
    anyos_std::process::sleep(9000);
    anyos_std::process::spawn_here(FORGER, "Forger --join=127.0.0.1 --password=Eikdal1903");
    anyos_std::process::sleep(5000);
}

/// A server that falls over and comes back, for guests to live through.
pub fn outage() {
    let server = anyos_std::process::spawn_here(FORGER, "Forger --server --world=Outage --creative");
    anyos_std::process::sleep(26_000);
    anyos_std::println!("forger: server killed, {}", anyos_std::process::kill(server));
    anyos_std::process::sleep(5000);
    anyos_std::process::spawn_here(FORGER, "Forger --server --world=Outage --creative");
    // It would end together with this process.
    anyos_std::process::sleep(600_000);
}

/// A guest of the game in this process.
pub fn visitor() {
    anyos_std::process::spawn_here(FORGER, "Forger --join=127.0.0.1 --aboard --fps-log");
}
