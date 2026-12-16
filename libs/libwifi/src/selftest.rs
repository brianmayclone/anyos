// SPDX-License-Identifier: MIT
//! Offline interoperability tests. No radio, system RNG, packets or keys from
//! the running system. Fixtures are a subset of wpa_core 33.0.0 tests/vectors.txt
//! (BSD-2-Clause, see LICENSE.wpa_core). Fixed nonces are confined to this file.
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
        },
    };
    let prepared = if sae {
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
    station.disconnect();
    check!(!station.ready(), "disconnect");
    Ok(())
}

#[test]
fn station_vectors() {
    for case in CASES {
        assert_eq!(run(case), Ok(()), "{case}");
    }
}
