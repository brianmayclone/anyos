//! Watches a new Wi-Fi driver until it has made a connection. If it makes none
//! although a known network is there, the former driver returns without a
//! restart. What counts is in `libwindrivers::wifi_trial`, the packages are in
//! `libdevices::wireless`.
use super::{only_one, windows_update, wireless, Result};
use anyos_std::{net, println, process, sys};
use libwindrivers::wifi_trial::{End, Mark, Sight, Verdict, Watch};

const LOCK: &str = "/System/Drivers/nt.wifi-lock";
const STEP: u32 = 250;
/// Time for a driver to start, in steps
const STOPPED: u32 = 60_000 / STEP;

/// The network that the present driver is connected to
pub fn connected() -> Option<u64> {
    let now = net::wifi_status();
    (now.connected && address()).then(|| wireless::network(&now.ssid[..now.ssid_len]))
}
fn address() -> bool {
    net::adapters().iter().any(|a| a.wifi && a.ip != [0; 4] && a.ip[..2] != [169, 254])
}
fn sight(former: Option<u64>) -> Sight {
    if !net::wifi_available() {
        return Sight::Absent;
    }
    let now = net::wifi_status();
    match now.state {
        net::WifiState::Disconnected => Sight::Idle,
        net::WifiState::Scanning => Sight::Scanning,
        net::WifiState::Connected => Sight::Linked(address()),
        _ => Sight::Joining(former == Some(wireless::network(&now.ssid[..now.ssid_len]))),
    }
}
fn end() -> End {
    use net::WifiRefusal::*;
    match net::wifi_refusal() {
        // Answers that the driver loses look like a wrong password.
        Some(Password | Handshake | Unsupported) if net::wifi_saved() => End::Driver,
        Some(Password | Handshake | Unsupported) => End::Network,
        Some(Association | Interrupted) => End::Driver,
        _ => End::Other,
    }
}

/// Another search for drivers can take long without a network. That is just when
/// the former driver is needed, so wait for its end.
fn alone() -> Result<anyos_std::fs::File> {
    loop {
        match only_one(super::DRIVERS) {
            Err("busy") => {}
            done => return done,
        }
    }
}
/// Watch in a process of its own: an installation ends before that.
pub fn start() {
    let tid = process::spawn("/System/bin/sysupdate", "sysupdate wifi-trial");
    if tid != 0 && tid < process::STOPPED {
        process::detach(tid);
    }
}
/// `resumed`: at a start of anyOS
pub fn run(resumed: bool) -> Result<()> {
    if process::getuid() != 0 {
        return Err("admin");
    }
    let Ok(_only) = only_one(LOCK) else {
        // The one that watches already sees the new trial too.
        return Ok(());
    };
    if resumed {
        for d in windows_update::devices()?.iter().filter(|d| d.wireless()) {
            wireless::resume(&d.board).map_err(|_| "storage")?;
        }
    }
    let mut followed = !resumed;
    while let Some(mark) = wireless::trials().into_iter().next() {
        match watch(&mark, followed) {
            Verdict::Good => {
                let _change = alone()?;
                if wireless::trials().contains(&mark) {
                    wireless::accept(&mark).map_err(|_| "storage")?;
                    println!("WIFI TRIAL GOOD");
                }
            }
            Verdict::Bad => back(&mark)?,
            // Another driver took its place.
            Verdict::Wait => {}
        }
        followed = true;
    }
    Ok(())
}
/// Whether the Windows driver of this card runs, if it has the card
fn state(id: [u16; 2]) -> Option<bool> {
    let card = sys::driver_targets().into_iter().find(|t| !t.usb && t.id == id)?;
    sys::windows_driver_status(card.place).map(|[_, status]| status == "running")
}
/// `Wait` if this trial is over for another reason
fn watch(mark: &Mark, followed: bool) -> Verdict {
    let start = || Watch::new(sys::uptime_ms(), followed && mark.network.is_some());
    let mut watch = start();
    let mut stopped = 0;
    for step in 1u32.. {
        process::sleep(STEP);
        if step % 8 == 0 && !wireless::trials().contains(mark) {
            break;
        }
        match state(mark.id) {
            Some(true) => stopped = 0,
            Some(false) if stopped >= STOPPED => return Verdict::Bad,
            Some(false) => {
                stopped += 1;
                continue;
            }
            // The driver of anyOS has the card, or it is gone. That says
            // nothing about this one.
            None => {
                watch = start();
                continue;
            }
        }
        let found = step % 4 == 0 && !net::wifi_scan_results(1).is_empty();
        match watch.step(sys::uptime_ms(), sight(mark.network), found, end) {
            Verdict::Wait => {}
            done => return done,
        }
    }
    Verdict::Wait
}
fn back(mark: &Mark) -> Result<()> {
    let _change = alone()?;
    if !wireless::trials().contains(mark) {
        return Ok(());
    }
    let all = windows_update::devices()?;
    let Some(d) = all.iter().find(|d| d.id == mark.id) else {
        wireless::forget(mark.id);
        return Ok(());
    };
    if !wireless::go_back(&d.board).map_err(|_| "storage")? {
        wireless::accept(mark).map_err(|_| "storage")?;
        return Ok(());
    }
    windows_update::remember_for_good(mark.id, &mark.version);
    let started = sys::start_windows_driver(d.at) == 0;
    wireless::tell(!started);
    println!("WIFI TRIAL BACK");
    Ok(())
}
