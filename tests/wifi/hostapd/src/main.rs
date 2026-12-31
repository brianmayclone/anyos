// SPDX-License-Identifier: MIT
//! The Wi-Fi client of anyOS against the real hostapd, all cases at once.
use libwifi::{
    station::{worker::{Radio, Refused, Worker}, Capabilities, Target},
    wpa_core::EntropyError,
    Beacon,
};
use std::{
    fs::File,
    io::{Read, Write},
    process::{ChildStdin, Command, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

const KEY: &str = "bench-1234";
const RAW: &str = "00112233445566778899aabbccddeeffffeeddccbbaa99887766554433221100";
const LOCAL: [u8; 6] = [2, 0xca, 0x11, 0xab, 0x1e, 1];
/// Time to stay connected, in milliseconds
const STAY: u64 = 3500;

#[derive(Clone, Copy, PartialEq, Debug)]
enum End {
    Stays,
    /// Connected, then the access point ends it
    Ended,
    WrongPassword,
}
use End::*;

struct Case {
    name: &'static str,
    ap: &'static str,
    /// Password of the access point and of the station
    keys: [&'static str; 2],
    end: End,
    /// What the access point must report
    says: &'static [&'static str],
}
const fn case(name: &'static str, ap: &'static str, says: &'static [&'static str]) -> Case {
    Case { name, ap, keys: [KEY; 2], end: Stays, says }
}

const PROTECTED: &[&str] = &["ASKED", "ANSWERED", "LEFT sealed"];
const CASES: &[Case] = &[
    case("wpa2", "", &["akm 2", "LEFT plain"]),
    case("wpa2-pmf-optional", "pmf", &["akm 2"]),
    case("wpa2-messages-twice", "twice", &[]),
    case("wpa2-lossy", "lose=4", &[]),
    case("wpa2-group-renewal", "rekey", &["EAPOL sealed", "GROUP KEY 1", "GROUP KEY 2"]),
    case("wpa2-beside-wpa", "wpa", &["akm 2"]),
    case("wpa2-beside-wpa-renewal", "wpa rekey", &["EAPOL sealed", "GROUP KEY 2"]),
    case("wpa2-tkip-group", "tkip", &["akm 2"]),
    case("wpa2-tkip-group-renewal", "tkip rekey", &["EAPOL sealed", "GROUP KEY 1", "GROUP KEY 2"]),
    // A capable adapter takes WPA3, one without protected management WPA2.
    case("mixed", "mixed attack", &["h2e 0", "SAE ACCEPTED", "akm 400", "ASKED", "ANSWERED", "LEFT sealed"]),
    case("mixed-both", "mixed-both attack", &["h2e 1", "SAE ACCEPTED", "akm 400", "ASKED", "ANSWERED", "LEFT sealed"]),
    case("mixed-renewal", "mixed-both rekey", &["GROUP KEY 1", "GROUP KEY 2", "GROUP KEY 4", "GROUP KEY 5"]),
    case("mixed-lossy", "mixed-both lose=4", &["SAE ACCEPTED", "akm 400"]),
    case("mixed-simple-adapter", "mixed", &["akm 2"]),
    Case { keys: [RAW; 2], ..case("mixed-raw-key", "mixed", &["akm 2"]) },
    case("wpa2-pmf-required", "mfp attack", PROTECTED),
    case("wpa2-pmf-sha256", "mfp sha256 attack", PROTECTED),
    case("wpa2-pmf-renewal", "mfp rekey attack", PROTECTED),
    case("wpa2-pmf-try-later", "mfp later", &["LATER"]),
    Case { keys: [RAW; 2], ..case("wpa2-raw-key", "", &[]) },
    Case { keys: ["Grüße aus Köln €"; 2], ..case("wpa2-umlauts", "", &[]) },
    Case { keys: ["  !\"§$%&/()=?`´\\ "; 2], ..case("wpa2-signs-and-spaces", "", &[]) },
    Case { keys: [KEY, "bench-1235"], end: WrongPassword, ..case("wpa2-wrong", "", &["WRONG KEY"]) },
    Case { keys: [KEY, "bench-1235"], end: WrongPassword, ..case("mixed-wrong", "mixed", &["SAE commit"]) },
    Case { keys: [KEY, "bench-1235"], end: WrongPassword, ..case("mixed-wrong-simple-adapter", "mixed", &["WRONG KEY"]) },
    case("wpa3-loop", "sae attack", &["h2e 0", "SAE ACCEPTED", "akm 400", "ASKED", "ANSWERED", "LEFT sealed"]),
    case("wpa3-h2e", "sae-h2e attack", &["h2e 1", "SAE ACCEPTED", "akm 400", "ASKED", "ANSWERED", "LEFT sealed"]),
    case("wpa3-both", "sae-both", &["h2e 1", "SAE ACCEPTED"]),
    // As with a Windows driver, which knows only the older method
    case("wpa3-both-windows", "sae-both", &["h2e 0", "SAE ACCEPTED"]),
    case("wpa3-loop-token", "sae token", &["token 32", "SAE ACCEPTED"]),
    case("wpa3-h2e-token", "sae-h2e token", &["token 32", "SAE ACCEPTED"]),
    case("wpa3-renewal", "sae-h2e rekey", &["GROUP KEY 1", "GROUP KEY 2", "GROUP KEY 4", "GROUP KEY 5"]),
    case("wpa3-lossy", "sae-h2e lose=4", &["SAE ACCEPTED"]),
    case("wpa3-loop-lossy", "sae lose=3", &["SAE ACCEPTED"]),
    case("wpa3-try-later", "sae-h2e later", &["LATER"]),
    Case { keys: ["Grüße"; 2], ..case("wpa3-short-umlauts", "sae-h2e", &[]) },
    Case { keys: [KEY, "bench-1235"], end: WrongPassword, ..case("wpa3-loop-wrong", "sae", &["SAE WRONG PASSWORD"]) },
    Case { keys: [KEY, "bench-1235"], end: WrongPassword, ..case("wpa3-h2e-wrong", "sae-h2e", &["SAE WRONG PASSWORD"]) },
    Case { end: Ended, ..case("wpa3-farewell", "sae-h2e end=unicast", &[]) },
    Case { end: Ended, ..case("wpa3-farewell-to-all", "sae-h2e end=group", &[]) },
    Case { end: Ended, ..case("wpa3-session-lost", "sae-h2e end=restart", &["UNREADABLE"]) },
];

struct Air {
    out: ChildStdin,
    open: bool,
}
impl Radio for Air {
    fn transmit(&mut self, _: u64, frame: &[u8]) -> bool {
        let mut bytes = (frame.len() as u16).to_le_bytes().to_vec();
        bytes.extend(frame);
        self.out.write_all(&bytes).is_ok()
    }
    fn associated(&mut self, _: u64, _: u16) -> bool {
        true
    }
    fn authorize(&mut self, _: u64) -> bool {
        self.open = true;
        true
    }
    fn close(&mut self, _: u64) {}
}
type Source = fn(&mut [u8; 32]) -> Result<(), EntropyError>;
fn random(out: &mut [u8; 32]) -> Result<(), EntropyError> {
    File::open("/dev/urandom").and_then(|mut f| f.read_exact(out)).map_err(|_| EntropyError)
}

/// The report of the access point, and what is wrong
fn run(ap: &str, case: &Case) -> (String, Option<String>) {
    let mut child = Command::new(ap)
        .args(case.ap.split_whitespace())
        .env("AP_KEY", case.keys[0])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("access point");
    let mut frames = child.stdout.take().unwrap();
    let mut errors = child.stderr.take().unwrap();
    let report = thread::spawn(move || {
        let mut text = Vec::new();
        let _ = errors.read_to_end(&mut text);
        String::from_utf8_lossy(&text).into_owned()
    });
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || loop {
        let mut n = [0; 2];
        if frames.read_exact(&mut n).is_err() {
            return;
        }
        let mut frame = vec![0; usize::from(u16::from_le_bytes(n))];
        if frames.read_exact(&mut frame).is_err() || sender.send(frame).is_err() {
            return;
        }
    });
    let mut air = Air { out: child.stdin.take().unwrap(), open: false };
    let result = join(case, &receiver, &mut air);
    // Time for the farewell
    thread::sleep(Duration::from_millis(50));
    drop(air);
    let _ = child.wait();
    let report = report.join().unwrap();
    let wrong = match result {
        Err(why) => Some(why),
        Ok(end) if end != case.end => Some(format!("{end:?} instead of {:?}", case.end)),
        Ok(_) => case
            .says
            .iter()
            .find(|text| !report.contains(*text))
            .map(|text| format!("access point does not report {text:?}"))
            .or_else(|| {
                ["PLAIN DATA", "BAD FRAME", "REPLAY"]
                    .iter()
                    .find(|text| report.contains(*text))
                    .map(|text| format!("access point reports {text:?}"))
            })
            .or_else(|| {
                // Once SAE has begun, the station must not try WPA2.
                let changed = report.contains("SAE commit")
                    && ["akm 2\n", "WRONG KEY"].iter().any(|text| report.contains(text));
                changed.then(|| "station went from SAE to WPA2".into())
            }),
    };
    (report, wrong)
}

fn join(case: &Case, air_in: &mpsc::Receiver<Vec<u8>>, air: &mut Air) -> Result<End, String> {
    let b = air_in.recv_timeout(Duration::from_secs(5)).map_err(|_| "no beacon")?;
    let beacon = Beacon::parse(u16::from_le_bytes([b[34], b[35]]), &b[36..]).ok_or("beacon")?;
    if !beacon.security().accepts(case.keys[1].as_bytes()) {
        return Err(format!("{:?} does not accept the password", beacon.security()));
    }
    let peer: [u8; 6] = b[16..22].try_into().unwrap();
    let target = Target {
        station: LOCAL,
        peer,
        ssid: beacon.ssid.ok_or("name")?,
        beacon: &beacon,
        // What the drivers with this client declare
        radio: Capabilities {
            ccmp: true,
            pmf: !case.name.contains("simple"),
            sae_loop_only: case.name.contains("windows"),
            ..Default::default()
        },
    };
    let start = Instant::now();
    let now = || start.elapsed().as_millis() as u64;
    let mut worker = Worker::start(target, case.keys[1].as_bytes(), random as Source, 1, 0, air)
        .map_err(|why| format!("refused: {why:?}"))?;
    let (mut ethernet, mut scratch) = ([0; 1600], [0; 1700]);
    let (mut ready, mut sent, mut everyone, mut echoes) = (None, 0u64, 0u64, 0u64);
    let mut last = 0;
    let tkip = case.ap.contains("tkip");
    loop {
        let result = match air_in.recv_timeout(Duration::from_millis(5)) {
            Ok(mut frame) => worker.receive(1, now(), &mut frame, &mut ethernet, air),
            Err(_) => worker.tick(now(), air).map(|()| 0),
        };
        match result {
            Err(_) if ready.is_some() => {
                return if case.end == Ended && everyone > 0 {
                    Ok(Ended)
                } else {
                    Err(format!("connection lost after {} ms", now()))
                };
            }
            Err(_) if worker.refused() == Some(Refused::Password) || worker.key_rejected() => {
                return Ok(WrongPassword);
            }
            Err(why) => return Err(format!("{why:?} after {} ms, {:?}", now(), worker.refused())),
            Ok(n) if n > 0 && ethernet[..6] == [255; 6] => {
                everyone += 1;
                last = now();
            }
            Ok(n) if n > 0 => echoes += 1,
            Ok(_) => {}
        }
        if ready.is_none() && worker.ready() {
            ready = Some(now());
        }
        let Some(since) = ready else { continue };
        if !air.open {
            return Err("ready without the port".into());
        }
        if now() >= since + 50 * (sent + 1) {
            sent += 1;
            let mut packet = [0; 100];
            packet[..6].copy_from_slice(&peer);
            packet[6..12].copy_from_slice(&LOCAL);
            packet[12..14].copy_from_slice(&[8, 0]);
            // The data port may be closed for a moment during a renewal.
            worker.send(1, &packet, &mut scratch, air);
        }
        if now() > since + STAY {
            let lossy = case.ap.contains("lose");
            if echoes < sent / 3 || !lossy && echoes + 5 < sent {
                return Err(format!("{echoes} of {sent} packets came back"));
            }
            if !tkip && (everyone < 15 || now() - last > 500) {
                return Err(format!("{everyone} packets to everyone, last after {last} ms"));
            }
            worker.disconnect(air);
            return Ok(Stays);
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let chosen: Vec<_> = CASES
        .iter()
        .filter(|c| args.get(1).map_or(true, |name| c.name == name))
        .collect();
    let failed = thread::scope(|scope| {
        let runs: Vec<_> =
            chosen.iter().map(|case| (case, scope.spawn(|| run(&args[0], case)))).collect();
        let mut failed = 0;
        for (case, run) in runs {
            let (report, wrong) = run.join().unwrap();
            match wrong {
                None => println!("ok      {}", case.name),
                Some(why) => {
                    failed += 1;
                    println!("FAILED  {}: {why}\n{report}", case.name);
                }
            }
        }
        failed
    });
    println!("{} of {} cases passed", chosen.len() - failed, chosen.len());
    std::process::exit(i32::from(failed > 0 || chosen.is_empty()));
}
