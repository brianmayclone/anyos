// SPDX-License-Identifier: MIT
//! Offline interoperability tests. No radio, system RNG, packets or keys from
//! the running system. Fixtures are a subset of wpa_core 33.0.0 tests/vectors.txt
//! (BSD-2-Clause, see LICENSE.wpa_core). Fixed nonces are confined to this file.
//! Additional Ethernet and MPDU vectors use Python cryptography AESCCM over
//! these published test keys with a four-byte synthetic payload.
use crate::{
    station::{Capabilities, Station, Target},
    Beacon,
};
use alloc::{format, vec::Vec};
use wpa_core::{Action, AuthFrameRx, Cipher, Disposition, EntropyError, KeyType, Mode, Submission};

const STA: [u8; 6] = [2, 0xca, 0x11, 0xab, 0x1e, 1];
const AP: [u8; 6] = [6, 0xde, 0xca, 0xfb, 0xad, 2];
pub const CASES: [&str; 8] = [
    "wpa_tkip", "wpa_ccmp", "ccmp", "derived", "pmf", "psk256", "sae", "h2e",
];

fn hex(name: &str) -> &'static str {
    include_str!("station-vectors.txt")
        .lines()
        .filter_map(|s| s.split_once(' '))
        .find(|(label, _)| *label == name)
        .unwrap()
        .1
}

fn bytes(name: &str) -> Vec<u8> {
    let source = hex(name);
    (0..source.len())
        .step_by(2)
        .map(|pos| u8::from_str_radix(&source[pos..pos + 2], 16).unwrap())
        .collect()
}

fn material(actual: &[u8], expected: &[u8]) -> bool {
    match actual.len() {
        16 => actual == expected,
        32 if expected.len() == 32 => {
            actual[..16] == expected[..16]
                && actual[16..24] == expected[24..32]
                && actual[24..32] == expected[16..24]
        }
        _ => false,
    }
}

/// Reports only the stage, never key material or credentials.
pub fn run(case: &str) -> Result<(), &'static str> {
    macro_rules! check {
        ($condition:expr,$name:literal) => {
            if !($condition) {
                return Err($name);
            }
        };
    }
    check!(CASES.contains(&case), "unknown case");
    let v = |field: &str| bytes(&format!("{case}_{field}"));
    let sae = matches!(case, "sae" | "h2e");
    let legacy = case.starts_with("wpa_");
    let ssid = if sae { v("ssid") } else { b"IEEE".to_vec() };
    let mut ies = v("ie");
    if case == "h2e" {
        ies.extend_from_slice(&[244, 1, 0x20]);
    }
    let bss = Beacon::parse(16, &ies).ok_or("beacon")?;
    let target = Target {
        station: STA,
        peer: AP,
        ssid: &ssid,
        beacon: &bss,
        radio: Capabilities {
            ccmp: true,
            pmf: true,
            tkip: true,
            group_tkip: false,
            sae_loop_only: false,
            ofdm_only: false,
        },
    };
    if case == "ccmp" {
        raw_exchange(target)?;
    }
    let mut prepared = if sae {
        let mut rng_values = ["sta_rand", "sta_mask"].into_iter();
        let mut rng = |out: &mut [u8; 32]| {
            out.copy_from_slice(&v(rng_values.next().ok_or(EntropyError)?));
            Ok(())
        };
        let (mut exchange, updates) = target
            .sae(&v("password"), &mut rng)
            .map_err(|_| "SAE init")?;
        check!(
            updates.frames().len() == 1 && updates.frames()[0].body() == v("sta_commit"),
            "SAE commit"
        );
        let commit = AuthFrameRx {
            seq: 1,
            status_code: if case == "h2e" { 126 } else { 0 },
            body: &v("ap_commit"),
        };
        let reply = exchange.sae.handle_frame(AP, commit);
        check!(
            reply.frames().len() == 1 && reply.frames()[0].body() == v("sta_confirm"),
            "SAE confirm"
        );
        let _ = exchange.sae.handle_frame(
            AP,
            AuthFrameRx {
                seq: 2,
                status_code: 0,
                body: &v("ap_confirm"),
            },
        );
        exchange.finish().map_err(|_| "SAE peer confirmation")?
    } else if case == "ccmp" {
        target
            .software_wpa2(hex("pmk").as_bytes(), || true)
            .map_err(|_| "software CCMP")?
    } else {
        let mode = match case {
            "wpa_tkip" => Mode::Wpa1(Cipher::Tkip),
            "wpa_ccmp" => Mode::Wpa1(Cipher::Ccmp128),
            "pmf" => Mode::Wpa2Pmf,
            "psk256" => Mode::Wpa2PmfSha256,
            _ => Mode::Wpa2(Cipher::Ccmp128),
        };
        let password = if case == "derived" {
            b"password"
        } else {
            hex("pmk").as_bytes()
        };
        target.psk(mode, password, || true).map_err(|_| "PSK")?
    };
    check!(!prepared.ies().is_empty(), "association IEs");
    if case == "ccmp" {
        let own = prepared.ies().to_vec();
        // Other suites, protected management frames, damaged lengths
        for (at, value) in [(7, 2), (19, 6), (20, 0x80), (1, 21)] {
            let mut other = own.clone();
            other[at] = value;
            check!(prepared.adopt(&other).is_err(), "foreign element");
        }
        // Replay counters and an empty list of key identifiers
        let mut other = own.clone();
        other[1] = 22;
        other[20] = 0x3c;
        other.extend_from_slice(&[0, 0]);
        check!(prepared.adopt(&other).is_ok() && prepared.ies() == other, "driver element");
        check!(prepared.adopt(&own[..20]).is_err(), "cut element");
        check!(prepared.adopt(&own).is_ok() && prepared.ies() == own, "own element");
    }
    if case == "pmf" {
        let own = prepared.ies().to_vec();
        // A driver that turned on the protection by itself leaves open whether
        // it demands it. Without the protection it is another profile.
        for (flags, fits) in [(0xbc, true), (0x3c, false)] {
            let mut other = own[..20].to_vec();
            other[1] = 26;
            other.extend_from_slice(&[flags, 0, 0, 0, 0, 0x0f, 0xac, 6]);
            check!(prepared.adopt(&other).is_ok() == fits, "driver element with protection");
        }
        check!(prepared.adopt(&own).is_ok() && prepared.ies() == own, "own element");
    }
    let mut station = Station::new(|out: &mut [u8; 32]| {
        out.copy_from_slice(&bytes("snonce"));
        Ok(())
    })
    .map_err(|_| "station")?;
    let id = station
        .associated(AP, prepared, 0)
        .map_err(|_| "association")?;
    check!(
        station.receive(id, STA, &v("m1"), 0) == Ok(Disposition::Discarded),
        "peer"
    );
    let mut out = [0; 96];
    if case == "ccmp" {
        check!(
            station.protect(id, &v("eth_tx"), 1, &mut out).is_none()
                && station
                    .unprotect(id, &mut v("frame_rx"), &mut out)
                    .is_none(),
            "premature CCMP"
        );
    }
    let mut installed = 0u8;
    for (time, input, output) in [
        (1, "m1", "m2"),
        (2, "m3", "m4"),
        (3, "group", "group_reply"),
    ] {
        if input == "group" && !legacy {
            break;
        }
        let packet = v(input);
        if input == "m3" {
            let mut invalid = packet.clone();
            invalid[81] ^= 1;
            check!(
                station.receive(id, AP, &invalid, time) == Ok(Disposition::Discarded)
                    && station.pending().is_none()
                    && !station.ready(),
                "MIC rejection"
            );
        }
        check!(
            station.receive(id, AP, &packet, time) == Ok(Disposition::Accepted),
            "EAPOL request"
        );
        let mut transmitted = false;
        while let Some((token, action)) = station.pending() {
            check!(!station.ready(), "premature port authorization");
            match action {
                Action::Transmit(frame) => {
                    check!(!transmitted && frame == v(output), "EAPOL response");
                    transmitted = true;
                }
                Action::Install(key) if key.kind == KeyType::Pairwise => {
                    check!(
                        installed == 0 && key.index == 0 && material(key.bytes(), &v("ptk")[32..]),
                        "PTK"
                    );
                    installed |= 1;
                }
                Action::Install(key) => {
                    check!(
                        installed == 1 && key.index == 1 && material(key.bytes(), &v("gtk")),
                        "GTK"
                    );
                    installed |= 2;
                }
                Action::InstallIgtk(key) => {
                    check!(
                        installed == 3
                            && key.key_id == 4
                            && key.bytes().as_slice() == v("igtk")
                            && key.ipn.as_slice() == v("ipn"),
                        "IGTK"
                    );
                    installed |= 4;
                }
                _ => return Err("unsupported action"),
            }
            station
                .confirm(token, Submission::Submitted, time)
                .map_err(|_| "completion")?;
        }
        check!(transmitted, "missing response");
    }
    let pmf = sae || matches!(case, "pmf" | "psk256");
    check!(
        station.ready() && installed == if pmf { 7 } else { 3 },
        "port"
    );
    if case == "ccmp" {
        let eth = v("eth_tx");
        check!(
            station.protect(id, &eth, 1, &mut out[..8]).is_none(),
            "short TX"
        );
        let n = station.protect(id, &eth, 1, &mut out).ok_or("CCMP TX")?;
        check!(out[..n] == v("frame_tx"), "CCMP output");
        check!(
            station.protect(id, &eth, 2, &mut out) == Some(n) && out[24] == 2,
            "CCMP PN"
        );
        out.fill(0);
        check!(
            station
                .unprotect(id, &mut v("frame_stale"), &mut out)
                .is_none(),
            "GTK RSC"
        );
        for (frame, plain) in [
            ("frame_rx", "eth_rx"),
            ("frame_qos", "eth_rx"),
            ("frame_group", "eth_group"),
        ] {
            let mut invalid = v(frame);
            *invalid.last_mut().unwrap() ^= 1;
            out.fill(0);
            check!(
                station.unprotect(id, &mut invalid, &mut out).is_none() && out == [0; 96],
                "CCMP MIC"
            );
            let n = station
                .unprotect(id, &mut v(frame), &mut out)
                .ok_or("CCMP RX")?;
            check!(out[..n] == v(plain), "CCMP Ethernet");
            check!(
                station.unprotect(id, &mut v(frame), &mut out).is_none(),
                "CCMP replay"
            );
        }
    }
    check!(!station.key_rejected(), "key taken for a wrong one");
    station.disconnect();
    if case == "ccmp" {
        check!(
            station.protect(id, &v("eth_tx"), 1, &mut out).is_none()
                && station
                    .unprotect(id, &mut v("frame_rx"), &mut out)
                    .is_none(),
            "closed CCMP"
        );
    }
    check!(!station.ready(), "disconnect");
    Ok(())
}

#[test]
fn station_vectors() {
    for case in CASES {
        assert_eq!(run(case), Ok(()), "{case}");
    }
}

fn raw_exchange(target: Target<'_>) -> Result<(), &'static str> {
    use crate::station::worker::{Radio, Worker};
    #[derive(Default)]
    struct Adapter {
        sent: Vec<u8>,
        associated: bool,
        online: bool,
        closed: bool,
        fail: bool,
    }
    impl Radio for Adapter {
        fn transmit(&mut self, g: u64, mpdu: &[u8]) -> bool {
            if g != 1 || self.fail || self.closed {
                return false;
            }
            self.sent = mpdu.to_vec();
            true
        }
        fn associated(&mut self, g: u64, aid: u16) -> bool {
            self.associated = g == 1 && aid == 42;
            self.associated
        }
        fn authorize(&mut self, g: u64) -> bool {
            self.online = g == 1 && self.associated && !self.closed;
            self.online
        }
        fn close(&mut self, g: u64) {
            self.closed = g == 1;
            self.online = false;
        }
    }
    fn response(subtype: u8, body: &[u8]) -> Vec<u8> {
        let mut frame = alloc::vec![0u8;24];
        frame[0] = subtype;
        frame[4..10].copy_from_slice(&STA);
        frame[10..16].copy_from_slice(&AP);
        frame[16..22].copy_from_slice(&AP);
        if subtype == 8 {
            frame[1] = 2;
            frame.extend_from_slice(&[0xaa, 0xaa, 3, 0, 0, 0, 0x88, 0x8e]);
        }
        frame.extend_from_slice(body);
        frame
    }
    let start = |adapter: &mut Adapter| {
        Worker::start(
            target,
            hex("pmk").as_bytes(),
            |out: &mut [u8; 32]| {
                out.copy_from_slice(&bytes("snonce"));
                Ok(())
            },
            1,
            0,
            adapter,
        )
        .map_err(|_| "raw start")
    };
    let mut scratch = [0; 128];
    let mut radio = Adapter::default();
    let mut worker = start(&mut radio)?;
    if worker.tick(10_000, &mut radio).is_ok() || !radio.closed {
        return Err("raw timeout");
    }
    // A lost request is repeated, and the end of an older session at the AP
    // does not end the new attempt.
    let mut radio = Adapter::default();
    let mut worker = start(&mut radio)?;
    radio.sent.clear();
    let mut old = response(0xa0, &[8, 0]);
    worker
        .receive(1, 100, &mut old, &mut scratch, &mut radio)
        .map_err(|_| "raw older session")?;
    let quiet = radio.sent.is_empty();
    worker.tick(500, &mut radio).map_err(|_| "raw repeat")?;
    if !quiet || radio.closed || radio.sent.first() != Some(&0xb0) {
        return Err("raw repeat");
    }
    let mut radio = Adapter::default();
    let mut worker = start(&mut radio)?;
    radio.fail = true;
    let mut auth = response(0xb0, &[0, 0, 2, 0, 0, 0]);
    if worker
        .receive(1, 1, &mut auth, &mut scratch, &mut radio)
        .is_ok()
        || !radio.closed
    {
        return Err("raw failed TX");
    }
    let mut radio = Adapter::default();
    let mut worker = start(&mut radio)?;
    worker
        .receive(0, 1, &mut auth, &mut scratch, &mut radio)
        .map_err(|_| "raw stale")?;
    if radio.sent.first() != Some(&0xb0) || radio.sent.get(24..) != Some(&[0, 0, 1, 0, 0, 0]) {
        return Err("raw auth frame");
    }
    worker
        .receive(1, 2, &mut auth, &mut scratch, &mut radio)
        .map_err(|_| "raw auth")?;
    if radio.sent.first() != Some(&0)
        || radio.sent.get(30..34) != Some(b"IEEE")
        || radio.sent.get(50) != Some(&48)
    {
        return Err("raw assoc frame");
    }
    worker
        .receive(
            1,
            3,
            &mut response(0x10, &[0x11, 4, 0, 0, 42, 0xc0]),
            &mut scratch,
            &mut radio,
        )
        .map_err(|_| "raw associate")?;
    for (time, req, reply) in [(4, "ccmp_m1", "ccmp_m2"), (5, "ccmp_m3", "ccmp_m4")] {
        if !radio.associated
            || radio.online
            || worker.send(1, &bytes("ccmp_eth_tx"), &mut scratch, &mut radio)
        {
            return Err("raw premature");
        }
        worker
            .receive(
                1,
                time,
                &mut response(8, &bytes(req)),
                &mut scratch,
                &mut radio,
            )
            .map_err(|_| "raw exchange")?;
        if radio.sent.get(..2) != Some(&[8, 1])
            || radio.sent.get(32..) != Some(bytes(reply).as_slice())
        {
            return Err("raw reply");
        }
    }
    if !worker.ready()
        || !radio.online
        || worker.send(0, &bytes("ccmp_eth_tx"), &mut scratch, &mut radio)
        || !worker.send(1, &bytes("ccmp_eth_tx"), &mut scratch, &mut radio)
        || radio.sent[24..] != bytes("ccmp_frame_tx")[24..]
    {
        return Err("raw TX");
    }
    let n = worker
        .receive(1, 6, &mut bytes("ccmp_frame_rx"), &mut scratch, &mut radio)
        .map_err(|_| "raw RX")?;
    if scratch[..n] != bytes("ccmp_eth_rx") {
        return Err("raw ethernet");
    }
    if worker
        .receive(1, 7, &mut response(0xc0, &[3, 0]), &mut scratch, &mut radio)
        .is_ok()
        || !radio.closed
        || worker.ready()
    {
        return Err("raw deauth");
    }
    Ok(())
}

/// An access point with another key repeats its first message, with a higher
/// counter, as it cannot use the reply.
#[test]
fn only_a_repeated_question_speaks_against_the_password() {
    let v = |field: &str| bytes(&format!("ccmp_{field}"));
    let ies = v("ie");
    let bss = Beacon::parse(16, &ies).unwrap();
    let prepared = || {
        let target = Target { station: STA, peer: AP, ssid: b"IEEE", beacon: &bss, radio: Capabilities::default() };
        target.software_wpa2(b"another password", || true).unwrap()
    };
    let mut station = Station::new(|out: &mut [u8; 32]| {
        out.copy_from_slice(&bytes("snonce"));
        Ok(())
    })
    .unwrap();
    let id = station.associated(AP, prepared(), 0).unwrap();
    assert!(!station.key_rejected());
    for round in 1..=3u8 {
        let mut question = v("m1");
        question[16] = question[16].wrapping_add(round);
        assert_eq!(station.receive(id, AP, &question, round.into()), Ok(Disposition::Accepted));
        while let Some((token, _)) = station.pending() {
            station.confirm(token, Submission::Submitted, round.into()).unwrap();
        }
        assert_eq!(station.key_rejected(), round >= 2);
    }
    // Still known after the end, but not in the next attempt
    station.disconnect();
    assert!(station.key_rejected());
    station.associated(AP, prepared(), 10).unwrap();
    assert!(!station.key_rejected());
}
