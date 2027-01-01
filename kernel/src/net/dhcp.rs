//! DHCP client -- obtains IP configuration from a DHCP server.
//! Implements the 4-step handshake: DISCOVER -> OFFER -> REQUEST -> ACK.

use super::{lease::Times, types::{Ipv4Addr, MacAddr}};
use alloc::vec;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU32, Ordering};

static NEXT_XID: AtomicU32 = AtomicU32::new(1);
struct Exchange {
    mac: MacAddr,
    generation: u64,
    xid: u32,
    asked: u64,
}

const DHCP_SERVER_PORT: u16 = 67;
const DHCP_CLIENT_PORT: u16 = 68;

const DHCP_DISCOVER: u8 = 1;
const DHCP_OFFER: u8 = 2;
const DHCP_REQUEST: u8 = 3;
const DHCP_ACK: u8 = 5;
const DHCP_NAK: u8 = 6;

/// How long to wait for an answer, the first and the second time. A link that
/// has just come up can take a second to let anything through.
const ANSWER_MS: [u32; 2] = [1000, 2000];

/// The server does not let us have the address.
pub const REFUSED: &str = "DHCP address refused";

const DHCP_MAGIC: [u8; 4] = [99, 130, 83, 99];

/// The network configuration obtained from a successful DHCP exchange.
pub struct DhcpResult {
    pub generation: u64,
    pub ip: Ipv4Addr,
    pub mask: Ipv4Addr,
    pub gateway: Ipv4Addr,
    pub dns: Ipv4Addr,
    pub server_ip: Ipv4Addr,
    pub mac: MacAddr,
    /// `uptime_ms` before the question. The time of the address counts from there.
    pub asked: u64,
    /// `None` for an address that does not end
    pub times: Option<Times>,
}

fn exchange(generation: u64) -> Option<(Exchange, Ipv4Addr)> {
    let cfg = super::links::config(generation)?;
    let xid = NEXT_XID.fetch_add(1, Ordering::Relaxed);
    let exchange = Exchange {
        mac: cfg.mac,
        generation,
        xid: xid.wrapping_add(crate::arch::hal::timer_current_ticks()),
        asked: super::uptime_ms(),
    };
    Some((exchange, cfg.ip))
}

/// The port, given back also after an error
struct Port;
impl Port {
    fn take() -> Result<Self, &'static str> {
        if super::udp::bind(DHCP_CLIENT_PORT) { Ok(Self) } else { Err("DHCP busy") }
    }
}
impl Drop for Port {
    fn drop(&mut self) {
        super::udp::unbind(DHCP_CLIENT_PORT);
    }
}

/// Ask to keep an address that is in use: its server, or all without one.
pub fn renew(generation: u64, ip: Ipv4Addr, server: Option<Ipv4Addr>) -> Result<DhcpResult, &'static str> {
    let Some((exchange, current)) = exchange(generation) else {
        return Err("physical link changed");
    };
    if current != ip {
        return Err("address changed");
    }
    let to = server.unwrap_or(Ipv4Addr::BROADCAST);
    let mac = super::next_station(generation, to).ok_or("no way to the DHCP server")?;
    let _port = Port::take()?;
    let mut request = build_dhcp_packet(DHCP_REQUEST, &exchange, Ipv4Addr::ZERO, Ipv4Addr::ZERO);
    // The address is ours, so the answer comes to it and not to everybody.
    request[10] = 0;
    request[12..16].copy_from_slice(&ip.0);
    super::udp::send_raw(ip, to, mac, DHCP_CLIENT_PORT, DHCP_SERVER_PORT, &request, generation);
    let answer = wait_dhcp_response(DHCP_ACK, ANSWER_MS[1], &exchange)?;
    if answer.ip == ip { Ok(answer) } else { Err("DHCP answer for another address") }
}

/// Run DHCP discovery and return the assigned configuration.
pub fn discover(expected_generation: Option<u64>) -> Result<DhcpResult, &'static str> {
    let generation = expected_generation.unwrap_or_else(super::physical_generation);
    let Some((exchange, _)) = exchange(generation) else {
        return Err("physical link changed");
    };
    let _port = Port::take()?;

    let discover = build_dhcp_packet(DHCP_DISCOVER, &exchange, Ipv4Addr::ZERO, Ipv4Addr::ZERO);
    let offer = match ask(&discover, "DISCOVER", DHCP_OFFER, &exchange) {
        Ok(offer) => offer,
        Err(_) => return Err("no DHCP OFFER (no server responded to DISCOVER)"),
    };
    crate::serial_verbose_println!("  DHCP: OFFER received - IP {}", offer.ip);

    if !super::links::alive(generation) {
        return Err("link changed");
    }
    let request = build_dhcp_packet(DHCP_REQUEST, &exchange, offer.ip, offer.server_ip);
    let ack = match ask(&request, "REQUEST", DHCP_ACK, &exchange) {
        Ok(ack) => ack,
        Err(_) => return Err("no DHCP ACK after REQUEST"),
    };
    crate::serial_verbose_println!("  DHCP: ACK received");

    Ok(ack)
}

/// Send to everybody and wait, twice at most. An answer to the first one
/// still counts later, as both have the same number.
fn ask(packet: &[u8], name: &str, answer: u8, exchange: &Exchange) -> Result<DhcpResult, &'static str> {
    let mut result = Err("DHCP timeout");
    for ms in ANSWER_MS {
        super::udp::send_raw(
            Ipv4Addr::ZERO,
            Ipv4Addr::BROADCAST,
            MacAddr::BROADCAST,
            DHCP_CLIENT_PORT,
            DHCP_SERVER_PORT,
            packet,
            exchange.generation,
        );
        crate::serial_verbose_println!("  DHCP: {} sent", name);
        result = wait_dhcp_response(answer, ms, exchange);
        if result.is_ok() || matches!(result, Err(REFUSED)) || !super::links::alive(exchange.generation) {
            break;
        }
    }
    result
}

fn wait_dhcp_response(
    expected_type: u8,
    timeout_ms: u32,
    exchange: &Exchange,
) -> Result<DhcpResult, &'static str> {
    let start = crate::arch::hal::timer_current_ticks();
    let timeout_ticks = (u64::from(timeout_ms) * crate::arch::hal::timer_frequency_hz() / 1000) as u32;

    loop {
        if !super::links::alive(exchange.generation) {
            return Err("link changed");
        }
        super::poll();

        if let Some(dgram) = super::udp::recv(DHCP_CLIENT_PORT) {
            if dgram.src_port == DHCP_SERVER_PORT {
                if expected_type == DHCP_ACK && parse_dhcp_response(&dgram.data, DHCP_NAK, exchange).is_some() {
                    return Err(REFUSED);
                }
                if let Some(result) = parse_dhcp_response(&dgram.data, expected_type, exchange) {
                    return Ok(result);
                }
            }
        }

        let now = crate::arch::hal::timer_current_ticks();
        if now.wrapping_sub(start) >= timeout_ticks {
            return Err("DHCP timeout");
        }

        super::wait_for_poll_progress();
    }
}

fn build_dhcp_packet(
    msg_type: u8,
    exchange: &Exchange,
    requested_ip: Ipv4Addr,
    server_ip: Ipv4Addr,
) -> Vec<u8> {
    let mut pkt = vec![0u8; 300]; // DHCP minimum packet

    pkt[0] = 1; // Op: BOOTREQUEST
    pkt[1] = 1; // HType: Ethernet
    pkt[2] = 6; // HLen: MAC length
    pkt[3] = 0; // Hops

    pkt[4..8].copy_from_slice(&exchange.xid.to_be_bytes());

    // Secs
    pkt[8] = 0;
    pkt[9] = 0;
    // Flags: broadcast
    pkt[10] = 0x80;
    pkt[11] = 0x00;

    // Client MAC
    pkt[28..34].copy_from_slice(&exchange.mac.0);

    // Magic cookie
    pkt[236..240].copy_from_slice(&DHCP_MAGIC);

    // DHCP options
    let mut off = 240;

    // Option 53: DHCP Message Type
    pkt[off] = 53;
    pkt[off + 1] = 1;
    pkt[off + 2] = msg_type;
    off += 3;

    // Who renews an address sends neither.
    if msg_type == DHCP_REQUEST && requested_ip != Ipv4Addr::ZERO {
        // Option 50: Requested IP
        pkt[off] = 50;
        pkt[off + 1] = 4;
        pkt[off + 2..off + 6].copy_from_slice(&requested_ip.0);
        off += 6;

        // Option 54: Server Identifier
        pkt[off] = 54;
        pkt[off + 1] = 4;
        pkt[off + 2..off + 6].copy_from_slice(&server_ip.0);
        off += 6;
    }

    // Option 55: Parameter Request List
    pkt[off] = 55;
    pkt[off + 1] = 3;
    pkt[off + 2] = 1; // Subnet mask
    pkt[off + 3] = 3; // Router
    pkt[off + 4] = 6; // DNS
    off += 5;

    // End option
    pkt[off] = 255;

    pkt.truncate(off + 1);
    pkt
}

fn parse_dhcp_response(data: &[u8], expected_type: u8, exchange: &Exchange) -> Option<DhcpResult> {
    if data.len() < 240 {
        return None;
    }

    // Verify magic cookie
    if data[236..240] != DHCP_MAGIC {
        return None;
    }

    // Check op is BOOTREPLY
    if data[0..3] != [2, 1, 6]
        || data[4..8] != exchange.xid.to_be_bytes()
        || data[28..34] != exchange.mac.0
    {
        return None;
    }

    // Your IP address (yiaddr)
    let ip = Ipv4Addr([data[16], data[17], data[18], data[19]]);

    // Server IP (siaddr)
    let mut server_ip = Ipv4Addr([data[20], data[21], data[22], data[23]]);

    // Parse options
    let mut mask = Ipv4Addr::new(255, 255, 255, 0);
    let mut gateway = Ipv4Addr::ZERO;
    let mut dns = Ipv4Addr::ZERO;
    let mut msg_type: u8 = 0;
    let (mut end, mut renew, mut rebind) = (None, None, None);

    let mut off = 240;
    while off < data.len() {
        let opt = data[off];
        if opt == 255 {
            break;
        } // End
        if opt == 0 {
            off += 1;
            continue;
        } // Pad
        if off + 1 >= data.len() {
            break;
        }
        let len = data[off + 1] as usize;
        if off + 2 + len > data.len() {
            break;
        }

        let seconds = || data[off + 2..].first_chunk().map(|b| u32::from_be_bytes(*b));
        match opt {
            51 if len == 4 => end = seconds(),
            58 if len == 4 => renew = seconds(),
            59 if len == 4 => rebind = seconds(),
            53 if len >= 1 => msg_type = data[off + 2],
            1 if len >= 4 => {
                mask = Ipv4Addr([data[off + 2], data[off + 3], data[off + 4], data[off + 5]])
            }
            3 if len >= 4 => {
                gateway = Ipv4Addr([data[off + 2], data[off + 3], data[off + 4], data[off + 5]])
            }
            6 if len >= 4 => {
                dns = Ipv4Addr([data[off + 2], data[off + 3], data[off + 4], data[off + 5]])
            }
            54 if len >= 4 => {
                server_ip = Ipv4Addr([data[off + 2], data[off + 3], data[off + 4], data[off + 5]])
            }
            _ => {}
        }

        off += 2 + len;
    }

    if msg_type != expected_type {
        return None;
    }

    Some(DhcpResult {
        generation: exchange.generation,
        ip,
        mask,
        gateway,
        dns,
        server_ip,
        mac: exchange.mac,
        asked: exchange.asked,
        times: Times::new(end, renew, rebind),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reply_must_match_link_exchange() {
        let exchange = Exchange {
            mac: MacAddr([2, 1, 2, 3, 4, 5]),
            generation: 7,
            xid: 0x12345678,
            asked: 0,
        };
        let mut reply = vec![0u8; 244];
        reply[0..3].copy_from_slice(&[2, 1, 6]);
        reply[4..8].copy_from_slice(&exchange.xid.to_be_bytes());
        reply[28..34].copy_from_slice(&exchange.mac.0);
        reply[236..240].copy_from_slice(&DHCP_MAGIC);
        reply[240..244].copy_from_slice(&[53, 1, DHCP_ACK, 255]);
        assert_eq!(
            parse_dhcp_response(&reply, DHCP_ACK, &exchange)
                .unwrap()
                .generation,
            7
        );
        reply[4] ^= 1;
        assert!(parse_dhcp_response(&reply, DHCP_ACK, &exchange).is_none());
        reply[4] ^= 1;
        reply[28] ^= 1;
        assert!(parse_dhcp_response(&reply, DHCP_ACK, &exchange).is_none());
    }
}
