// SPDX-License-Identifier: MIT
//! EAP framing and state machine tests. TLS interoperability is checked
//! separately by eap_bearssl.rs.
#![cfg(feature = "station")]

use libwifi::eap::{Error, Response, Session, TlsClient, TlsError};

const AP: [u8; 6] = [2, 1, 2, 3, 4, 5];
const OTHER: [u8; 6] = [2, 1, 2, 3, 4, 6];

#[derive(Default)]
struct Fixture {
    state: usize,
}

impl TlsClient for Fixture {
    fn exchange(&mut self, input: &[u8]) -> Result<Vec<u8>, TlsError> {
        self.state += 1;
        match (self.state, input) {
            (1, []) => Ok(vec![7; 1025]),
            (2, [1, 2, 3, 4]) => Ok(Vec::new()),
            _ => Err(TlsError),
        }
    }

    fn export_msk(&self, out: &mut [u8; 64]) -> Result<(), TlsError> {
        if self.state != 2 {
            return Err(TlsError);
        }
        out[..32].fill(42);
        Ok(())
    }
}

fn session() -> Session<Fixture> {
    Session::new(Fixture::default(), AP, b"station", 100).unwrap()
}

fn packet(code: u8, id: u8, method: &[u8]) -> Vec<u8> {
    let [hi, lo] = (4 + method.len() as u16).to_be_bytes();
    let mut frame = vec![2, 0, hi, lo, code, id, hi, lo];
    frame.extend_from_slice(method);
    frame
}

fn reply(s: &mut Session<Fixture>, id: u8, request: &[u8]) -> Vec<u8> {
    let Response::Send(frame) = s.receive(AP, &packet(1, id, request), 105).unwrap() else {
        panic!("no response")
    };
    assert_eq!(frame, packet(2, id, &frame[8..]));
    frame[8..].to_vec()
}

#[test]
fn duplicates_replay_the_same_fragment_without_advancing_tls() {
    let mut s = session();
    assert_eq!(reply(&mut s, 252, &[1]), b"\x01station");
    assert_eq!(reply(&mut s, 253, &[4]), [3, 13]);
    let first = reply(&mut s, 254, &[13, 32]);
    assert_eq!(&first[..6], &[13, 192, 0, 0, 4, 1]);
    assert_eq!(first.len(), 1030);
    assert_eq!(first, reply(&mut s, 254, &[13, 32]));
    assert!(matches!(
        s.receive(AP, &packet(1, 254, &[13, 0]), 105),
        Ok(Response::Ignore)
    ));
    assert_eq!(reply(&mut s, 255, &[13, 0]), [13, 0, 7]);
    let fragment = [13, 192, 0, 0, 0, 4, 1, 2];
    for _ in 0..2 {
        assert_eq!(reply(&mut s, 0, &fragment), [13, 0]);
    }
    assert!(matches!(
        s.receive(AP, &packet(3, 0, &[]), 105),
        Ok(Response::Ignore)
    ));
    assert_eq!(reply(&mut s, 1, &[13, 0, 3, 4]), [13, 0]);
    assert!(matches!(
        s.receive(OTHER, &packet(3, 1, &[]), 106),
        Ok(Response::Ignore)
    ));
    assert!(matches!(
        s.receive(AP, &packet(3, 0, &[]), 106),
        Ok(Response::Ignore)
    ));
    let success = packet(3, 1, &[]);
    let Response::Authenticated(pmk) = s.receive(AP, &success, 107).unwrap() else {
        panic!("missing result")
    };
    assert_eq!(&pmk[..], &[42; 32]);
    assert!(matches!(s.receive(AP, &success, 108), Err(Error::Expired)));
}

#[test]
fn failure_timeout_and_incomplete_exchange_do_not_produce_results() {
    let mut s = session();
    reply(&mut s, 1, &[1]);
    assert!(matches!(
        s.receive(AP, &packet(4, 2, &[]), 110),
        Ok(Response::Ignore)
    ));
    assert!(matches!(
        s.receive(AP, &packet(4, 1, &[]), 111),
        Err(Error::Rejected)
    ));
    assert_eq!(s.tick(112), Err(Error::Expired));
    let mut s = session();
    reply(&mut s, 2, &[13, 32]);
    reply(&mut s, 3, &[13, 0]);
    assert!(matches!(
        s.receive(AP, &packet(3, 3, &[]), 111),
        Err(Error::Tls)
    ));
    let mut s = session();
    assert_eq!(s.tick(60099), Ok(()));
    assert_eq!(s.tick(60100), Err(Error::Expired));
}

#[test]
fn framing_and_fragment_lengths_are_checked_before_tls() {
    let mut s = session();
    let mut identity = packet(1, 0, &[1]);
    for len in 0..identity.len() {
        assert!(matches!(
            s.receive(AP, &identity[..len], 101),
            Ok(Response::Ignore)
        ));
    }
    identity.extend_from_slice(&[0; 32]);
    assert!(matches!(
        s.receive(AP, &identity, 102),
        Ok(Response::Send(_))
    ));
    for method in [
        &[13, 64, 1][..],
        &[13, 192, 0, 1, 0, 1, 1],
        &[13, 128, 0, 0, 0, 2, 1],
        &[13, 32],
    ] {
        let mut s = session();
        reply(&mut s, 2, &[13, 32]);
        reply(&mut s, 3, &[13, 0]);
        assert!(matches!(
            s.receive(AP, &packet(1, 4, method), 110),
            Err(Error::Invalid)
        ));
        assert_eq!(s.tick(111), Err(Error::Expired));
    }
}
