//! The work of the program for anyOS, on the development machine.
#![cfg(all(feature = "host", feature = "system"))]
use libprep::{chips::CHIPS, release, release::Release, system::*};
use std::{
    fs,
    io::{Read, Write},
    net::TcpListener,
    sync::{Arc, Mutex},
};

fn place(name: &str) -> String {
    let p = std::env::temp_dir().join(format!("anyos-libprep-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&p);
    fs::create_dir_all(&p).unwrap();
    p.to_str().unwrap().into()
}
fn content() -> Vec<u8> {
    (0..3_000_000u32).map(|n| (n * 7 / 3) as u8).collect()
}
/// Serves `/image` in answers of at most `cut` bytes, and its checksum.
fn server(cut: usize, ranges: bool, damaged: bool) -> (String, Arc<Mutex<Vec<usize>>>) {
    let door = TcpListener::bind("127.0.0.1:0").unwrap();
    let at = format!("http://{}", door.local_addr().unwrap());
    let asked = Arc::new(Mutex::new(Vec::new()));
    let log = asked.clone();
    std::thread::spawn(move || {
        for mut s in door.incoming().flatten() {
            let mut b = [0; 4096];
            let n = s.read(&mut b).unwrap();
            let head = String::from_utf8_lossy(&b[..n]).to_string();
            let mut data = content();
            if head.starts_with("GET /sums") {
                let hex: String = libtls::crypto::sha256::sha256(&data).iter().map(|b| format!("{b:02x}")).collect();
                let text = format!("{hex}  anyos-x86_64.iso\n");
                let _ = write!(s, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{text}", text.len());
                continue;
            }
            if damaged {
                data[5] ^= 1;
            }
            let from = head.lines().find_map(|l| l.strip_prefix("Range: bytes=")?.trim_end_matches('-').parse().ok()).filter(|_| ranges).unwrap_or(0);
            log.lock().unwrap().push(from);
            let rest = &data[from..];
            let code = if from > 0 { "206 Partial Content" } else { "200 OK" };
            let _ = write!(s, "HTTP/1.1 {code}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", rest.len());
            let _ = s.write_all(&rest[..rest.len().min(cut)]);
        }
    });
    (at, asked)
}
fn plan(name: &str, at: &str) -> Plan {
    let folder = place(name);
    let release = Release {
        tag: "v1".into(),
        version: "1".into(),
        date: "2026-12-26".into(),
        preview: false,
        bytes: content().len() as u64,
        image: format!("{at}/image"),
        sums: format!("{at}/sums"),
    };
    Plan { cache: format!("{folder}/a/cache"), release, chips: Vec::new(), target: format!("{folder}/out.iso") }
}
fn names(plan: &Plan) -> Vec<String> {
    let folder = std::path::Path::new(&plan.target).parent().unwrap();
    let mut all: Vec<_> = fs::read_dir(folder).unwrap().flatten().map(|e| e.file_name().into_string().unwrap()).collect();
    all.sort();
    all
}

#[test]
fn continues_after_interruptions() {
    let (at, asked) = server(1_300_000, true, false);
    let plan = plan("resume", &at);
    let last = std::cell::Cell::new(0.0);
    run(&plan, &Stop::new(), &|_, part| {
        assert!(part >= last.get() && part <= 1.0, "{part} after {}", last.get());
        last.set(part);
    })
    .unwrap();
    assert_eq!(fs::read(&plan.target).unwrap(), content());
    assert_eq!(*asked.lock().unwrap(), [0, 1_300_000, 2_600_000]);
    assert_eq!((loaded(&plan.cache, &plan.release), last.get()), (plan.release.bytes, 1.0));
    // The kept installer serves again.
    run(&plan, &Stop::new(), &|_, _| {}).unwrap();
    assert_eq!(asked.lock().unwrap().len(), 3);
    forget(&plan.cache, &plan.release);
    assert_eq!(loaded(&plan.cache, &plan.release), 0);
}
#[test]
fn starts_over_where_a_server_cannot_continue() {
    let (at, _) = server(usize::MAX, false, false);
    let plan = plan("whole", &at);
    fs::create_dir_all(format!("{}/iso", plan.cache)).unwrap();
    fs::write(format!("{}/iso/v1.part", plan.cache), vec![9; 1_000_000]).unwrap();
    run(&plan, &Stop::new(), &|_, _| {}).unwrap();
    assert_eq!(fs::read(&plan.target).unwrap(), content());
}
#[test]
fn refuses_a_damaged_download() {
    let (at, asked) = server(usize::MAX, true, true);
    let plan = plan("damaged", &at);
    assert_eq!(run(&plan, &Stop::new(), &|_, _| {}).unwrap_err(), Error::Damaged);
    assert_eq!((names(&plan), asked.lock().unwrap().len()), (vec!["a".to_string()], 2));
}
#[test]
fn cancels_and_keeps_what_was_loaded() {
    let (at, _) = server(usize::MAX, true, false);
    let plan = plan("cancel", &at);
    let stop = Stop::new();
    let end = run(&plan, &stop, &|_, part| stop.set(part > 0.2));
    assert_eq!(end.unwrap_err(), Error::Stopped);
    assert_eq!(names(&plan), ["a"]);
    let have = loaded(&plan.cache, &plan.release);
    assert!(have >= 1 << 20 && have < plan.release.bytes, "{have}");
    stop.set(false);
    run(&plan, &stop, &|_, _| {}).unwrap();
    assert_eq!(fs::read(&plan.target).unwrap(), content());
}
#[test]
fn says_first_that_a_place_cannot_be_written() {
    let (at, asked) = server(usize::MAX, true, false);
    let mut plan = plan("nowhere", &at);
    plan.target = "/nowhere/out.iso".into();
    assert_eq!(run(&plan, &Stop::new(), &|_, _| {}).unwrap_err(), Error::Disk);
    assert!(asked.lock().unwrap().is_empty());
}

/// With a network: ANYOS_PREP_OUT=file.iso cargo test ... -- --ignored
/// Loads the newest release and one driver, about 1.7 GB.
#[test]
#[ignore]
fn makes_a_real_image() {
    let target = std::env::var("ANYOS_PREP_OUT").expect("ANYOS_PREP_OUT");
    let cache = format!("{target}.cache");
    let stop = Stop::new();
    let (all, current) = releases(&cache, &stop).unwrap();
    assert!(current);
    let release = all[release::newest(&all)].clone();
    let latest = release::latest(&stop).unwrap();
    assert_eq!((&latest.tag, latest.bytes, &latest.date), (&release.tag, release.bytes, &release.date));
    let wanted = std::env::var("ANYOS_PREP_DRIVERS").unwrap_or("wlan-intel-ax201".into());
    let chips: Vec<_> = CHIPS.iter().filter(|c| wanted.split(',').any(|w| c.key.starts_with(w))).collect();
    let plan = Plan { cache, release, chips, target };
    let done = run(&plan, &stop, &|_, _| {}).unwrap();
    println!("{done:?}");
    assert_eq!(done.added + done.missing.len(), plan.chips.len());
}
