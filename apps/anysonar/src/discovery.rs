//! Legacy-unicast mDNS queries and SSDP discovery, bounded and cancellable.
//! Ephemeral source ports request unicast replies, avoiding a shared port 5353.
use crate::{discovery_wire as wire, dns, scan, util};
use anyos_std::{format, String, Vec};
use core::sync::atomic::Ordering;
fn running() -> bool {
    scan::RUN.load(Ordering::Relaxed)
}

pub fn browse() {
    if !running() {
        return;
    }
    scan::ST.lock().status = String::from("Entdecke Dienste (mDNS / SSDP)…");
    browse_mdns();
    if running() {
        browse_ssdp();
    }
}
fn recv(port: u16, buf: &mut [u8]) -> Option<([u8; 4], u16, usize)> {
    let n = anyos_std::net::udp_recvfrom(port, buf);
    if n < 8 || n == u32::MAX {
        return None;
    }
    let n = (n as usize).min(buf.len());
    let size = u16::from_le_bytes([buf[6], buf[7]]) as usize;
    if size > n - 8 {
        return None;
    }
    let ip = [buf[0], buf[1], buf[2], buf[3]];
    if !util::is_local(&ip) {
        return None;
    }
    Some((ip, u16::from_le_bytes([buf[4], buf[5]]), size))
}
fn browse_mdns() {
    let Some(port) = util::udp_open(80) else { return };
    let mut queries: Vec<(String, u16)> = [
        "_services._dns-sd._udp.local",
        "_smb._tcp.local",
        "_ipp._tcp.local",
        "_printer._tcp.local",
        "_airplay._tcp.local",
        "_googlecast._tcp.local",
        "_hap._tcp.local",
        "_matter._tcp.local",
    ]
    .iter()
    .map(|s| (String::from(*s), 12))
    .collect();
    let mut sent: Vec<(String, u16)> = Vec::new();
    let mut services: Vec<(wire::Service, [u8; 4])> = Vec::new();
    let mut addresses: Vec<(String, [u8; 4])> = Vec::new();
    let mut buf = [0u8; 9008];
    for _ in 0..3 {
        for (name, ty) in core::mem::take(&mut queries) {
            if !running() || sent.len() >= 64 {
                break;
            }
            if sent.iter().any(|(n, t)| n.eq_ignore_ascii_case(&name) && *t == ty) {
                continue;
            }
            let query = dns::build_query(&name, ty, 0x534e, false);
            anyos_std::net::udp_sendto(&[224, 0, 0, 251], 5353, port, &query, 0);
            sent.push((name, ty));
            util::sleep(8);
        }
        let end = util::now_ms().wrapping_add(750);
        while running() && (end.wrapping_sub(util::now_ms()) as i32) > 0 {
            let Some((ip, src, len)) = recv(port, &mut buf) else {
                continue;
            };
            if src != 5353 {
                continue;
            }
            let Some(msg) = wire::mdns(&buf[8..8 + len]) else {
                continue;
            };
            for a in msg.addresses {
                if addresses.len() < 256 && !addresses.contains(&a) {
                    addresses.push(a);
                }
            }
            for new in msg.services {
                if let Some((old, _)) = services
                    .iter_mut()
                    .find(|(s, _)| s.instance.eq_ignore_ascii_case(&new.instance))
                {
                    if !new.target.is_empty() {
                        old.target = new.target;
                        old.port = new.port;
                    }
                    if !new.model.is_empty() {
                        old.model = new.model;
                    }
                } else if services.len() < 128 {
                    services.push((new, ip));
                }
            }
            for q in msg.queries {
                if queries.len() < 128 && !queries.contains(&q) {
                    queries.push(q);
                }
            }
        }
        if queries.is_empty() {
            break;
        }
    }
    util::udp_close(port);
    for (svc, source) in services {
        if svc.target.is_empty() || svc.port == 0 {
            continue;
        }
        let ip = addresses
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(&svc.target))
            .map(|(_, ip)| *ip)
            .unwrap_or(source);
        let title = svc.instance.split("._").next().unwrap_or(&svc.instance);
        let label = format!("{} · Port {}", svc.instance, svc.port);
        scan::discovered(ip, title, &svc.model, &[label]);
    }
}
fn browse_ssdp() {
    let Some(port) = util::udp_open(100) else { return };
    let query =
        b"M-SEARCH * HTTP/1.1\r\nHOST: 239.255.255.250:1900\r\nMAN: \"ssdp:discover\"\r\nMX: 1\r\nST: ssdp:all\r\n\r\n";
    anyos_std::net::udp_sendto(&[239, 255, 255, 250], 1900, port, query, 0);
    let end = util::now_ms().wrapping_add(1600);
    let mut buf = [0u8; 8200];
    let mut found: Vec<([u8; 4], wire::Ssdp)> = Vec::new();
    while running() && (end.wrapping_sub(util::now_ms()) as i32) > 0 {
        let Some((ip, src, len)) = recv(port, &mut buf) else {
            continue;
        };
        if src != 1900 {
            continue;
        }
        if let Some(reply) = wire::ssdp(&buf[8..8 + len]) {
            if found.len() < 24 && !found.iter().any(|(_, r)| r.location == reply.location) {
                found.push((ip, reply));
            }
        }
    }
    util::udp_close(port);
    for (ip, reply) in found {
        if !running() {
            break;
        }
        let mut title = String::new();
        let mut model = String::new();
        let mut device_type = String::new();
        if let Some((host, port, path)) = wire::http_location(&reply.location) {
            if let Some(target) = util::resolve(&host) {
                // Descriptor fetches stay at the answering local host. No redirects.
                if target == ip && util::is_local(&target) {
                    if let Some((200, xml)) = util::http_get(target, port, &host, &path, 16000, 1200, &scan::RUN) {
                        title = wire::xml_field(&xml, "friendlyName");
                        device_type = wire::xml_field(&xml, "deviceType");
                        let vendor = wire::xml_field(&xml, "manufacturer");
                        let name = wire::xml_field(&xml, "modelName");
                        model = format!("{} {}", vendor, name).trim().into();
                    }
                }
            }
        }
        let mut services = alloc::vec![reply.service];
        if !device_type.is_empty() {
            services.push(device_type);
        }
        scan::discovered(ip, &title, &model, &services);
    }
}
