// SPDX-License-Identifier: MIT
//! Standalone offline test application. Only the disposable test image
//! contains the synthetic certificates and the matching handshake.
#![no_std]
#![no_main]
use alloc::{vec, vec::Vec};
use libwifi::{
    eap::{Response, Session, TlsClient},
    tls::{BearSslClient, ClientConfig},
};
anyos_std::entry!(main);

const PEER: [u8; 6] = [2, 0, 0, 0, 0, 1];

fn send(session: &mut Session<impl TlsClient>, id: &mut u8, method: &[u8]) -> Vec<u8> {
    *id += 1;
    let [hi, lo] = ((4 + method.len()) as u16).to_be_bytes();
    let mut req = vec![2, 0, hi, lo, 1, *id, hi, lo];
    req.extend_from_slice(method);
    let response = session.receive(PEER, &req, 1).unwrap();
    let Response::Send(pkt) = response else {
        panic!("expected EAP-TLS response")
    };
    assert_eq!(&pkt[4..6], &[2, *id]);
    assert_eq!(pkt[8], 13);
    pkt
}

fn read(name: &str) -> Vec<u8> {
    anyos_std::fs::read_to_vec(&alloc::format!("/System/etc/tlsfixture/{}", name)).unwrap()
}

fn main() -> u32 {
    let ca = read("ca.der");
    let other = read("unrelated.der");
    let leaf = read("rsa.der");
    let key = read("rsa.pk8");
    let challenge = read("server");
    let mut finish = read("finish");
    let expected = read("msk");
    let chain = &[leaf.as_slice()];
    let unix_seconds = u64::from_be_bytes(read("time").try_into().unwrap());
    let cfg = || ClientConfig {
        server_name: "radius.test",
        ca_der: &ca,
        chain_der: chain,
        key_der: &key,
        unix_seconds,
        entropy: &[37; 32], // Test-only reproducible ClientHello and ECDHE share
    };
    let client = BearSslClient::new(cfg()).unwrap();
    let mut session = Session::new(client, PEER, b"station@test", 0).unwrap();
    let mut id = 0;
    let hello = send(&mut session, &mut id, &[13, 0x20]);
    assert!(hello[9] == 0 && hello[10..] == read("hello"));
    anyos_std::println!("PASS TLS12 ClientHello");
    let mut fragment = vec![13, 0xc0];
    fragment.extend_from_slice(&(challenge.len() as u32).to_be_bytes());
    fragment.extend_from_slice(&challenge[..600]);
    assert!(&send(&mut session, &mut id, &fragment)[8..] == [13, 0]);
    let mut rest = vec![13, 0];
    rest.extend_from_slice(&challenge[600..]);
    let mut reply = send(&mut session, &mut id, &rest);
    assert_eq!(reply[9], 0xc0);
    let len = u32::from_be_bytes(reply[10..14].try_into().unwrap()) as usize;
    let mut proof = reply[14..].to_vec();
    while reply[9] & 0x40 != 0 {
        reply = send(&mut session, &mut id, &[13, 0]);
        proof.extend_from_slice(&reply[10..]);
    }
    assert!(proof.len() == len && proof == read("proof"));
    anyos_std::println!("PASS EAP-TLS fragmentation and CertificateVerify");
    let mut final_flight = vec![13, 0];
    final_flight.extend_from_slice(&finish);
    assert!(&send(&mut session, &mut id, &final_flight)[8..] == [13, 0]);
    let response = session
        .receive(PEER, &[2, 0, 0, 4, 3, id, 0, 4], 2)
        .unwrap();
    let Response::Authenticated(pmk) = response else {
        panic!("expected PMK")
    };
    assert!(pmk[..] == expected[..32]);
    anyos_std::println!("PASS EAP-Success PMK");
    let mut msk = [0xff; 64];
    let mut full = BearSslClient::new(cfg()).unwrap();
    full.exchange(&[]).unwrap();
    full.exchange(&challenge).unwrap();
    assert!(full.export_msk(&mut msk).is_err() && msk == [0; 64]);
    full.exchange(&finish).unwrap();
    full.export_msk(&mut msk).unwrap();
    assert!(msk[..] == expected);
    anyos_std::println!("PASS RFC5216 MSK");
    for (test, bad) in [
        (
            "DNS",
            ClientConfig {
                server_name: "wrong.test",
                ..cfg()
            },
        ),
        (
            "CA",
            ClientConfig {
                ca_der: &other,
                ..cfg()
            },
        ),
        (
            "expiry",
            ClientConfig {
                unix_seconds: cfg().unix_seconds + 7 * 86400,
                ..cfg()
            },
        ),
    ] {
        let mut client = BearSslClient::new(bad).unwrap();
        client.exchange(&[]).unwrap();
        assert!(client.exchange(&challenge).is_err());
        assert!(client.export_msk(&mut msk).is_err() && msk == [0; 64]);
        anyos_std::println!("PASS reject {}", test);
    }
    *finish.last_mut().unwrap() ^= 1;
    for (test, first, last) in [
        ("corrupt Finished", challenge, finish),
        ("server-only TLS", read("oneway"), read("endone")),
    ] {
        let mut client = BearSslClient::new(cfg()).unwrap();
        client.exchange(&[]).unwrap();
        client.exchange(&first).unwrap();
        assert!(client.exchange(&last).is_err());
        assert!(client.export_msk(&mut msk).is_err() && msk == [0; 64]);
        anyos_std::println!("PASS reject {}", test);
    }
    anyos_std::println!("GUEST_EAP_TLS_OK");
    0
}
