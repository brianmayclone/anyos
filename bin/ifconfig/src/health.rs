//! `ifconfig --health`: what to look at when the network stopped. It fits on
//! one picture and shows no addresses or names of networks.
use anyos_std::{format, net, println, String};

fn ago(ms: Option<u32>) -> String {
    match ms {
        None => "never".into(),
        Some(ms) => format!("{}.{} s ago", ms / 1000, ms % 1000 / 100),
    }
}
fn yes(on: bool) -> &'static str {
    if on { "yes" } else { "no" }
}

pub fn show() {
    let Some(before) = net::health() else {
        println!("ifconfig: this system has no report about the network");
        return;
    };
    // Only a second look shows what still moves.
    anyos_std::process::sleep(3000);
    let Some(h) = net::health() else { return };
    let more = |now: u32, then: u32| now.wrapping_sub(then);

    println!("Network health, 3 seconds, uptime {} s", anyos_std::sys::uptime_ms() / 1000);
    println!("  received   {} (+{}), last {}", h.received, more(h.received, before.received), ago(h.received_ago));
    println!("  sent       {} (+{}), last {}", h.sent, more(h.sent, before.sent), ago(h.sent_ago));
    println!("  not sent   {} (+{})", h.not_sent, more(h.not_sent, before.not_sent));
    println!("  delivery   busy {}, waiting {}, taken back {}", yes(h.delivering), h.waiting, h.taken_back);
    println!("  router     last answer {}, neighbours {}", ago(h.router_ago), h.neighbors);
    println!("  DHCP       last lease {}, failed {}", ago(h.lease_ago), h.lease_failures);
    for a in net::adapters() {
        println!(
            "  {}  {}, link {}, on {}, preferred {}, address {}, router {}",
            a.name, a.driver, yes(a.link), yes(a.enabled), yes(a.preferred), yes(a.ip != [0; 4]), yes(a.gateway != [0; 4]),
        );
        let find = |h: &'_ net::Health| h.chips.iter().position(|c| c.generation == a.generation as u32);
        let Some(c) = find(&h).map(|i| &h.chips[i]) else {
            println!("        no numbers from this driver");
            continue;
        };
        let Some(b) = find(&before).map(|i| &before.chips[i]) else {
            println!("        became another adapter during the measurement, please try again");
            continue;
        };
        println!(
            "        interrupts {} (+{}), unread {}, unsent {}, state {:x} {:x} {:x}",
            c.interrupts, more(c.interrupts, b.interrupts), c.unread, c.unsent,
            c.registers[0], c.registers[1], c.registers[2],
        );
    }
}
