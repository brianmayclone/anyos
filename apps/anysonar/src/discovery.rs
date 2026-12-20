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
    if util::net_cfg().ip != [0;4] { browse_mdns(false); }
    if running() && util::net_cfg6().link_local != [0;16] { browse_mdns(true); }
    if running() {
        if util::net_cfg().ip != [0;4] { browse_ssdp(false); }
        if running() && util::net_cfg6().link_local != [0;16] { browse_ssdp(true); }
    }
}
fn recv(port:u16,buf:&mut[u8],v6:bool)->Option<(core::net::IpAddr,u16,usize,usize)>{
    let offset=if v6{24}else{8};
    let n=if v6{anyos_std::net::udp_recvfrom_v6_scoped(port,1,buf)}else{anyos_std::net::udp_recvfrom(port,buf)};
    if n==u32::MAX || (n as usize)<offset || n as usize>buf.len(){return None;}
    let (ip,src,len)=if v6{
        if u32::from_le_bytes(buf[20..24].try_into().ok()?)!=1{return None;}
        (core::net::IpAddr::V6(<[u8;16]>::try_from(&buf[..16]).ok()?.into()),u16::from_le_bytes([buf[16],buf[17]]),u16::from_le_bytes([buf[18],buf[19]]) as usize)
    }else{(core::net::IpAddr::from([buf[0],buf[1],buf[2],buf[3]]),u16::from_le_bytes([buf[4],buf[5]]),u16::from_le_bytes([buf[6],buf[7]]) as usize)};
    if len>n as usize-offset || !util::is_local_ip(ip){return None;}
    Some((ip,src,len,offset))
}
fn browse_mdns(v6:bool) {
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
    let mut services: Vec<(wire::Service, core::net::IpAddr)> = Vec::new();
    let mut addresses: Vec<(String, core::net::IpAddr)> = Vec::new();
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
            if v6 {let ip:core::net::Ipv6Addr="ff02::fb".parse().unwrap();anyos_std::net::udp_sendto_v6_hop(&ip.octets(),1,5353,port,&query,255);}
            else {anyos_std::net::udp_sendto(&[224, 0, 0, 251],5353,port,&query,0);}
            sent.push((name, ty));
            util::sleep(8);
        }
        let end = util::now_ms().wrapping_add(750);
        while running() && (end.wrapping_sub(util::now_ms()) as i32) > 0 {
            let Some((ip, src, len,offset)) = recv(port, &mut buf,v6) else {
                continue;
            };
            if src != 5353 {
                continue;
            }
            let Some(msg) = wire::mdns(&buf[offset..offset + len]) else {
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
        let mut ips:Vec<core::net::IpAddr>=addresses.iter().filter(|(n,_)|n.eq_ignore_ascii_case(&svc.target)).map(|(_,ip)|*ip).filter(|ip|util::is_local_ip(*ip)).collect();
        if ips.is_empty(){ips.push(source);}
        let title = svc.instance.split("._").next().unwrap_or(&svc.instance);
        let label = format!("{} · Port {}", svc.instance, svc.port);
        for ip in ips{scan::discovered_from(ip,source,title,&svc.model,&[label.clone()]);}
    }
}
fn browse_ssdp(v6:bool) {
    let Some(port) = util::udp_open(100) else { return };
    let query =
        b"M-SEARCH * HTTP/1.1\r\nHOST: 239.255.255.250:1900\r\nMAN: \"ssdp:discover\"\r\nMX: 1\r\nST: ssdp:all\r\n\r\n";
    if v6 {let ip:core::net::Ipv6Addr="ff02::c".parse().unwrap();let query=format!("M-SEARCH * HTTP/1.1\r\nHOST: [ff02::c]:1900\r\nMAN: \"ssdp:discover\"\r\nMX: 1\r\nST: ssdp:all\r\n\r\n");anyos_std::net::udp_sendto_v6_hop(&ip.octets(),1,1900,port,query.as_bytes(),1);}
    else{anyos_std::net::udp_sendto(&[239,255,255,250],1900,port,query,0);}
    let end = util::now_ms().wrapping_add(1600);
    let mut buf = [0u8; 8200];
    let mut found: Vec<(core::net::IpAddr, wire::Ssdp)> = Vec::new();
    while running() && (end.wrapping_sub(util::now_ms()) as i32) > 0 {
        let Some((ip, src, len,offset)) = recv(port, &mut buf,v6) else {
            continue;
        };
        if src != 1900 {
            continue;
        }
        if let Some(reply) = wire::ssdp(&buf[offset..offset + len]) {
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
            if let Ok(target) = util::resolve_target(&host) {
                // Descriptor fetches stay at the answering local host. No redirects.
                if target.ip == ip && util::is_local_ip(target.ip) {
                    if let Some((200, xml)) = util::http_get(target.ip, port, &host, &path, 16000, 1200, &scan::RUN) {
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
