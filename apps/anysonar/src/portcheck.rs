//! Single-port check from the device monitor: probe one port right now and
//! write the finding into the port history. One check at a time; the result
//! of the latest checks stays visible next to the port.
use crate::port_log::State;
use crate::ports::{self, Probe, Proto};
use crate::util::{self, Lock, Pool};
use anyos_std::{format, String, Vec};

#[derive(Clone)]
pub struct Outcome {
    pub ip: core::net::IpAddr,
    pub port: u16,
    pub udp: bool,
    pub state: State,
    pub ms: u32,
    pub at: String,
}

static JOB: Lock<Option<(core::net::IpAddr, u16, bool)>> = Lock::new(None);
static LAST: Lock<Vec<Outcome>> = Lock::new(Vec::new());
static NOTICE: Lock<Option<String>> = Lock::new(None);

pub fn start(pool: &mut Pool, ip: core::net::IpAddr, port: u16, udp: bool) -> Result<(), String> {
    util::check_scan_ip(ip)?;
    if pool.busy() || JOB.lock().is_some() {
        return Err(String::from("Eine Prüfung läuft noch – einen Moment"));
    }
    *JOB.lock() = Some((ip, port, udp));
    if !pool.spawn(worker, "sonar-check") {
        *JOB.lock() = None;
        return Err(String::from("Prüfung konnte nicht gestartet werden"));
    }
    Ok(())
}

pub fn running(ip: core::net::IpAddr, port: u16, udp: bool) -> bool {
    *JOB.lock() == Some((ip, port, udp))
}

pub fn last(ip: core::net::IpAddr, port: u16, udp: bool) -> Option<Outcome> {
    LAST.lock().iter().find(|o| o.ip == ip && o.port == port && o.udp == udp).cloned()
}

pub fn take_notice() -> Option<String> {
    NOTICE.lock().take()
}

pub fn state_text(s: State) -> &'static str {
    match s {
        State::Open => "erreichbar (offen)",
        State::Closed => "geschlossen",
        State::Filtered => "keine Antwort (gefiltert)",
    }
}

fn worker() {
    let Some((ip, port, udp)) = *JOB.lock() else { return };
    let t0 = util::now_ms();
    let state = if udp {
        let r = ports::udp_probe_ip(ip, port);
        let st = if r.is_some() { State::Open } else { State::Filtered };
        crate::port_history::record(ip, port, true, st, ports::service_name(port, Proto::Udp), r.as_deref().unwrap_or(""));
        st
    } else {
        let st = ports::to_state(ports::tcp_probe_ip(ip, port, 2500));
        crate::port_history::record(ip, port, false, st, ports::service_name(port, Proto::Tcp), "");
        if st == State::Open {
            let (service, banner, _) = ports::grab_detail_ip(ip, port);
            crate::port_history::set_info(ip, port, false, &service, &banner);
        }
        st
    };
    let _ = Probe::Open;
    let ms = util::now_ms().wrapping_sub(t0);
    let at = crate::port_history::now();
    {
        let mut l = LAST.lock();
        l.retain(|o| !(o.ip == ip && o.port == port && o.udp == udp));
        l.insert(0, Outcome { ip, port, udp, state, ms, at });
        l.truncate(64);
    }
    *NOTICE.lock() = Some(format!(
        "{}:{} {} – {} ({} ms) · in der Historie vermerkt",
        util::ip_str(&ip),
        port,
        if udp { "UDP" } else { "TCP" },
        state_text(state),
        ms
    ));
    *JOB.lock() = None;
}
