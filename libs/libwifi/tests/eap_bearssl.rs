// SPDX-License-Identifier: MIT
//! Real cross-implementation TLS handshakes with one-use synthetic identities,
//! memory BIOs and pipes. Linux tests require cc, openssl and libssl headers.
#![cfg(all(feature = "bearssl", target_os = "linux"))]

use libwifi::eap::{Response, Session};

const FIXTURE_SCRIPT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/wifi/fixtures.sh");

include!("../../../tests/wifi/host.rs");

fn assert_no_key(client: &impl TlsClient) {
    let mut out = [0xff; 64];
    assert!(client.export_msk(&mut out).is_err());
    assert!(out.iter().all(|&b| b == 0));
}

#[test]
fn mutual_auth_requires_server_ca_name_time_client_signature_and_finished() {
    let data = Fixtures::new();
    let ca = data.read("ca.der");
    let other = data.read("unrelated.der");
    let leaf = data.read("ec.der");
    let key = data.read("ec.pk8");
    let chain = &[leaf.as_slice()];
    let cfg = || config(&ca, chain, &key);
    for invalid in [
        "",
        "*.test",
        "radius.test\0bad",
        "127.0.0.1",
        "radius..test",
    ] {
        assert!(BearSslClient::new(ClientConfig {
            server_name: invalid,
            ..cfg()
        })
        .is_err());
    }
    assert!(BearSslClient::new(ClientConfig {
        ca_der: &leaf,
        ..cfg()
    })
    .is_err());
    assert!(BearSslClient::new(ClientConfig {
        entropy: &[0; 32],
        ..cfg()
    })
    .is_err());
    assert!(BearSslClient::new(ClientConfig {
        key_der: &leaf,
        ..cfg()
    })
    .is_err());
    let mut early = BearSslClient::new(cfg()).unwrap();
    assert!(early.exchange(&[0x16]).is_err());
    assert!(early.exchange(&[]).is_err());
    for bad in [
        ClientConfig {
            server_name: "server.test",
            ..cfg()
        }, // CN, conflicting SAN
        ClientConfig {
            ca_der: &other,
            ..cfg()
        },
        ClientConfig {
            unix_seconds: cfg().unix_seconds + 7 * 86400,
            ..cfg()
        },
    ] {
        let mut client = BearSslClient::new(bad).unwrap();
        let mut server = data.peer(true);
        let (records, _) = server.feed(&client.exchange(&[]).unwrap());
        assert!(client.exchange(&records).is_err());
        assert_no_key(&client);
    }
    for (mutual, corrupt) in [(true, false), (true, true), (false, false)] {
        let mut client = BearSslClient::new(cfg()).unwrap();
        assert_no_key(&client);
        let mut server = data.peer(mutual);
        let (records, _) = server.feed(&client.exchange(&[]).unwrap());
        let reply = client.exchange(&records).unwrap();
        assert_no_key(&client);
        let (mut finished, expected) = server.feed(&reply);
        if corrupt {
            *finished.last_mut().unwrap() ^= 1;
        }
        if mutual && !corrupt {
            assert!(client.exchange(&finished).unwrap().is_empty());
            let mut actual = Zeroizing::new([0; 64]);
            client.export_msk(&mut actual).unwrap();
            assert!(*actual == *expected.unwrap());
        } else {
            assert!(client.exchange(&finished).is_err());
        }
        assert!(client.exchange(&[]).is_err());
        assert_no_key(&client);
    }
}

const AP: [u8; 6] = [2, 0, 0, 0, 0, 1];

fn send(session: &mut Session<impl TlsClient>, id: &mut u8, method: &[u8]) -> Vec<u8> {
    *id += 1;
    let [hi, lo] = ((4 + method.len()) as u16).to_be_bytes();
    let mut req = vec![2, 0, hi, lo, 1, *id, hi, lo];
    req.extend_from_slice(method);
    let response = session.receive(AP, &req, 1).unwrap();
    let Response::Send(pkt) = response else {
        panic!("expected EAP-TLS response")
    };
    assert_eq!(&pkt[4..6], &[2, *id]);
    assert_eq!(pkt[8], 13);
    pkt
}

#[test]
fn eap_tls_rsa_mutual_fragmented_both_directions_and_pmk() {
    let data = Fixtures::new();
    let ca = data.read("ca.der");
    let leaf = data.read("rsa.der");
    let key = data.read("rsa.pk8");
    let chain = &[leaf.as_slice()];
    let client = BearSslClient::new(config(&ca, chain, &key)).unwrap();
    let mut server = data.peer(true);
    let mut session = Session::new(client, AP, b"station@test", 0).unwrap();
    let mut id = 0;
    let hello = send(&mut session, &mut id, &[13, 0x20]);
    assert_eq!(hello[9], 0);
    let (records, _) = server.feed(&hello[10..]);
    assert!(records.len() > 600);
    let mut fragment = vec![13, 0xc0];
    fragment.extend_from_slice(&(records.len() as u32).to_be_bytes());
    fragment.extend_from_slice(&records[..600]);
    assert_eq!(&send(&mut session, &mut id, &fragment)[8..], &[13, 0]);
    let mut tail = vec![13, 0];
    tail.extend_from_slice(&records[600..]);
    let mut reply = send(&mut session, &mut id, &tail);
    assert_eq!(reply[9], 0xc0);
    let len = u32::from_be_bytes(reply[10..14].try_into().unwrap()) as usize;
    let mut flight = reply[14..].to_vec();
    while reply[9] & 0x40 != 0 {
        reply = send(&mut session, &mut id, &[13, 0]);
        flight.extend_from_slice(&reply[10..]);
    }
    assert_eq!(flight.len(), len);
    let (records, expected) = server.feed(&flight);
    let mut final_flight = vec![13, 0];
    final_flight.extend_from_slice(&records);
    assert_eq!(&send(&mut session, &mut id, &final_flight)[8..], &[13, 0]);
    let response = session.receive(AP, &[2, 0, 0, 4, 3, id, 0, 4], 2).unwrap();
    let Response::Authenticated(pmk) = response else {
        panic!("expected verified PMK")
    };
    assert!(pmk[..] == expected.unwrap()[..32]);
}
