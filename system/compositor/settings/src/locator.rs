//! AD controller discovery. DNS supplies candidate names only. The caller
//! must authenticate the selected LDAPS server independently.
extern crate alloc;
use alloc::{format, string::String, vec, vec::Vec};
type Result<T> = core::result::Result<T, &'static str>;

#[allow(dead_code)]
#[path = "../../../../apps/rdpclient/src/credssp/kerberos/srv.rs"]
mod srv;

const INVALID: &str = "Invalid domain controller DNS response.";
const MISSING: &str = "No domain controller was advertised for this domain.";
const SERVICES: [&str; 2] = ["_ldap._tcp.dc._msdcs", "_ldap._tcp"];

fn dns(name: &str) -> bool {
    name.len() <= 253
        && name.contains('.')
        && name.parse::<core::net::Ipv4Addr>().is_err()
        && name.split('.').all(|l| {
            (1..=63).contains(&l.len())
                && !l.starts_with('-')
                && !l.ends_with('-')
                && l.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
}

fn discover(
    domain: &str,
    mut rng: impl FnMut() -> Result<u32>,
    mut exchange: impl FnMut(&[u8], u16) -> Result<Vec<u8>>,
) -> Result<Vec<String>> {
    if !dns(domain) {
        return Err("Enter the AD DNS domain name.");
    }
    let domain = domain.to_ascii_lowercase();
    let suffix = format!(".{domain}");
    for service in SERVICES {
        let id = rng()? as u16;
        let query =
            srv::query_for(service, &domain, id).map_err(|_| "Invalid DNS domain length.")?;
        let packet = exchange(&query, id)?;
        // An LDAP locator advertises port 389. Only its DNS name is used
        // for the subsequent, separately pinned LDAPS connection on 636.
        let records = srv::parse_for(&packet, service, &domain, id, &mut rng, |host, port| {
            port == 389 && host.to_ascii_lowercase().ends_with(&suffix)
        })
        .map_err(|e| {
            if e == srv::UNAVAILABLE {
                MISSING
            } else {
                INVALID
            }
        })?;
        let mut names = Vec::new();
        for record in records {
            let name = record.name.to_ascii_lowercase();
            if !names.contains(&name) {
                names.push(name);
            }
        }
        if !names.is_empty() {
            return Ok(names);
        }
    }
    Err(MISSING)
}

#[cfg(not(test))]
fn random() -> Result<u32> {
    let mut bytes = [0; 4];
    if !anyos_std::sys::random_strong(&mut bytes) {
        return Err("Random source unavailable.");
    }
    Ok(u32::from_be_bytes(bytes))
}

#[cfg(not(test))]
pub fn controllers(dns: &str) -> Result<Vec<String>> {
    use anyos_std::net;
    let mut config = [0; 24];
    if net::get_config(&mut config) != 0 || config[12..16] == [0; 4] {
        return Err("Configure an AD DNS server first.");
    }
    let server: [u8; 4] = config[12..16].try_into().unwrap();
    discover(dns, random, |query, id| {
        let port = 49152 + (random()? as u16 % 16384);
        if net::udp_bind(port) == 0 {
            let mut buf = [0; 4105];
            let n = if net::udp_set_opt(port, 2, 1000) == 0
                && net::udp_sendto(&server, 53, port, query, 0) != u32::MAX
            {
                net::udp_recvfrom(port, &mut buf) as usize
            } else {
                0
            };
            net::udp_unbind(port);
            if (20..buf.len()).contains(&n)
                && buf[..4] == server
                && buf[4..6] == 53u16.to_le_bytes()
                && buf[8..10] == id.to_be_bytes()
                && buf[10] & 2 == 0
            {
                return Ok(buf[8..n].to_vec());
            }
        }
        // Retry large, truncated or missing UDP replies over TCP.
        tcp(&server, query)
    })
}

#[cfg(not(test))]
fn tcp(server: &[u8; 4], query: &[u8]) -> Result<Vec<u8>> {
    use anyos_std::{net, process, sys};
    const ERROR: &str = "The domain DNS server did not respond.";
    let fd = net::tcp_connect(server, 53, 1500);
    if fd == u32::MAX {
        return Err(ERROR);
    }
    let result = (|| {
        let start = sys::uptime_ms();
        let mut packet = (query.len() as u16).to_be_bytes().to_vec();
        packet.extend_from_slice(query);
        let mut pending = packet.as_slice();
        while !pending.is_empty() {
            let n = net::tcp_send(fd, pending) as usize;
            if n == 0 || n > pending.len() {
                return Err(ERROR);
            }
            pending = &pending[n..];
        }
        let read = |mut out: &mut [u8]| -> Result<()> {
            while !out.is_empty() {
                if sys::uptime_ms().wrapping_sub(start) >= 2500 {
                    return Err(ERROR);
                }
                let available = net::tcp_recv_available(fd);
                if available >= u32::MAX - 1 {
                    return Err(ERROR);
                }
                if available == 0 {
                    process::sleep(1);
                    continue;
                }
                let len = out.len().min(available as usize);
                let n = net::tcp_recv(fd, &mut out[..len]) as usize;
                if n == 0 || n > len {
                    return Err(ERROR);
                }
                out = &mut out[n..];
            }
            Ok(())
        };
        let mut length = [0; 2];
        read(&mut length)?;
        let mut response = vec![0; u16::from_be_bytes(length) as usize];
        read(&mut response)?;
        Ok(response)
    })();
    net::tcp_close(fd);
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    fn answer(query: &[u8], records: &[(u16, u16, &str)]) -> Vec<u8> {
        let mut reply = query.to_vec();
        reply[2] = 0x81;
        reply[7] = records.len() as u8;
        for &(priority, port, target) in records {
            reply.extend([0xc0, 12, 0, 33, 0, 1, 0, 0, 0, 60]);
            let mut r = priority.to_be_bytes().to_vec();
            r.extend([0, 1]);
            r.extend(port.to_be_bytes());
            if !target.is_empty() {
                for label in target.split('.') {
                    r.push(label.len() as u8);
                    r.extend(label.as_bytes());
                }
            }
            r.push(0);
            reply.extend((r.len() as u16).to_be_bytes());
            reply.extend(r);
        }
        reply
    }

    #[test]
    fn prefer_dc_service_sort_and_deduplicate() {
        let hosts = discover(
            "Lab.Test",
            || Ok(7),
            |q, id| {
                assert_eq!(q, srv::query_for(SERVICES[0], "lab.test", id).unwrap());
                Ok(answer(
                    q,
                    &[
                        (10, 389, "alt.lab.test"),
                        (0, 389, "DC.LAB.TEST"),
                        (0, 389, "dc.lab.test"),
                        (0, 389, "outside.test"),
                        (0, 636, "tls.lab.test"),
                    ],
                ))
            },
        )
        .unwrap();
        assert_eq!(hosts, ["dc.lab.test", "alt.lab.test"]);
    }

    #[test]
    fn fallback_only_after_absence() {
        for code in [0, 3] {
            let mut n = 0;
            let result = discover(
                "lab.test",
                || Ok(7),
                |q, id| {
                    assert_eq!(q, srv::query_for(SERVICES[n], "lab.test", id).unwrap());
                    n += 1;
                    if n == 1 {
                        let mut p = answer(q, &[]);
                        p[3] = code;
                        Ok(p)
                    } else {
                        Ok(answer(q, &[(0, 389, "dc.lab.test")]))
                    }
                },
            );
            assert_eq!(result.unwrap(), ["dc.lab.test"]);
            assert_eq!(n, 2);
        }
        for target in [
            "",
            "lab.test",
            "dc.notlab.test",
            "foreign.example",
            "bad_.lab.test",
        ] {
            let mut n = 0;
            assert!(discover(
                "lab.test",
                || Ok(7),
                |q, _| {
                    n += 1;
                    Ok(answer(q, &[(0, 389, target)]))
                }
            )
            .is_err());
            assert_eq!(n, 1);
        }
    }

    #[test]
    fn reject_invalid_question_ids_truncation_and_domains() {
        for domain in [
            "server",
            "127.0.0.1",
            "lab.test.",
            "dc..test",
            "-dc.test",
            "dc/name.test",
        ] {
            assert!(discover(domain, || Ok(7), |_, _| panic!()).is_err());
        }
        let query = srv::query_for(SERVICES[0], "lab.test", 7).unwrap();
        let reply = answer(&query, &[(0, 389, "dc.lab.test")]);
        for n in 0..reply.len() {
            assert!(discover("lab.test", || Ok(7), |_, _| Ok(reply[..n].to_vec())).is_err());
        }
        for pos in [0, 2, 14] {
            let mut bad = reply.clone();
            bad[pos] ^= 2;
            assert!(discover("lab.test", || Ok(7), |_, _| Ok(bad.clone())).is_err());
        }
    }

    #[test]
    fn kerberos_query_and_compression_stay_compatible() {
        let query = srv::query("lab.test", 11).unwrap();
        assert_eq!(&query[12..27], b"\x09_kerberos\x04_tcp");
        let mut reply = answer(&query, &[(0, 88, "dc1.lab.test")]);
        reply.truncate(reply.len() - 10);
        reply.extend([0xc0, 27]);
        reply[query.len() + 11] -= 8;
        let targets = srv::parse(&reply, "lab.test", 11, || Ok(3)).unwrap();
        assert_eq!(targets[0].name, "dc1.lab.test");
        assert_eq!(targets[0].port, 88);
    }
}
