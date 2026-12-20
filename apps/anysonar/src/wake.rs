use crate::{
    scan,
    util::{self, Lock},
    wol,
};
use anyos_std::{format, String};
use core::sync::atomic::{AtomicBool, Ordering};
pub static RUN: AtomicBool = AtomicBool::new(false);
pub static STATUS: Lock<String> = Lock::new(String::new());
static TARGET: Lock<(core::net::IpAddr,[u8;6])> = Lock::new((crate::address::UNRESOLVED,[0;6]));
pub fn start(pool: &mut util::Pool, ip: core::net::IpAddr) -> Result<(), String> {
    if pool.busy() || RUN.load(Ordering::Acquire) {
        return Err("Wake-on-LAN läuft bereits".into());
    }
    if !util::is_local_ip(ip) {
        return Err("Wake-on-LAN ist nur im eigenen Netz möglich".into());
    }
    let mac = scan::ST
        .lock()
        .devices
        .iter()
        .find(|d| d.ip == ip && d.link==util::active_link())
        .map(|d| d.mac)
        .ok_or("Gerät nicht gefunden")?;
    wol::packet(mac).ok_or("Keine geeignete MAC-Adresse bekannt")?;
    let cfg = util::net_cfg();
    wol::broadcast(cfg.ip,cfg.mask).ok_or("Wake-on-LAN benötigt einen IPv4-Broadcast-Sendeweg auf diesem Link")?;
    *TARGET.lock() = (ip, mac);
    *STATUS.lock() = format!("Wecke {}…", util::ip_str(&ip));
    RUN.store(true, Ordering::Release);
    if !pool.spawn(worker, "sonar-wol") {
        RUN.store(false, Ordering::Release);
        return Err("Konnte Wake-on-LAN nicht starten".into());
    }
    Ok(())
}
fn worker() {
    let (ip, mac) = *TARGET.lock();
    let cfg = util::net_cfg();
    let result = (|| {
        let packet = wol::packet(mac)?;
        let broadcast = wol::broadcast(cfg.ip, cfg.mask)?;
        let port = util::udp_open(100)?;
        anyos_std::net::udp_set_opt(port, 1, 1);
        let sent = anyos_std::net::udp_sendto(&broadcast, 9, port, &packet, 0);
        util::udp_close(port);
        if sent == u32::MAX {
            return None;
        }
        let sent_at = util::now_ms();
        let end = sent_at.wrapping_add(60_000);
        let mut seq = 45000u16;
        while RUN.load(Ordering::Relaxed) && (end.wrapping_sub(util::now_ms()) as i32) > 0 {
            seq = seq.wrapping_add(1);
            if let core::net::IpAddr::V4(ip)=ip{anyos_std::net::arp_sweep(&ip.octets(),1);}
            let ping = util::ping_ip(ip,seq,700) != u32::MAX;
            let arp = anyos_std::net::arp_table_aged().iter().any(|e| {
                core::net::IpAddr::from(e.ip) == ip && e.mac == mac && e.age_ms < 1500 && e.age_ms <= util::now_ms().wrapping_sub(sent_at)
            });
            if ping || arp {
                scan::wake_observed(ip);
                return Some(true);
            }
            util::sleep_while(1500, &RUN);
        }
        Some(false)
    })();
    *STATUS.lock() = match result {
        Some(true) => format!("{} ist wach", util::ip_str(&ip)),
        Some(false) if !RUN.load(Ordering::Relaxed) => String::from("Wake-on-LAN abgebrochen"),
        Some(false) => String::from("Keine Antwort – Wake-on-LAN im BIOS und Netzadapter prüfen"),
        None => String::from("Magic Packet konnte nicht gesendet werden"),
    };
    scan::checkpoint();
    RUN.store(false, Ordering::Release);
}
pub fn stop() {
    RUN.store(false, Ordering::Release);
}
