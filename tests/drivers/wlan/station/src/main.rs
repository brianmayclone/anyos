// SPDX-License-Identifier: MIT
//! Joins a WPA2 network with a physical adapter through VFIO, using the
//! station worker that anyOS uses. Obtains a lease and checks two-way
//! traffic with the gateway. The network and its password come from a
//! private file with `ssid=` and `password=` lines. Neither they nor any
//! address are printed.
use libwifi::{
    station::{
        worker::{Radio, Worker},
        Capabilities, Target,
    },
    wpa_core::EntropyError,
    Beacon, WifiSecurity,
};
use std::{cell::RefCell, collections::VecDeque, ffi::CString, os::raw::c_char, time::Instant};

#[repr(C)]
#[derive(Default)]
struct Device {
    ids: [u16; 4],
    revision: u8,
}
#[repr(C)]
#[derive(Clone, Default)]
struct Bss {
    bssid: [u8; 6],
    mhz: u16,
    interval: u16,
    dtim: u8,
    ssid: [u8; 32],
    ssid_length: u8,
    basic: u32,
    rates: u32,
}
extern "C" {
    fn vfio_open(bdf: *const c_char, group: *const c_char, dir: *const c_char, d: *mut Device) -> i32;
    fn vfio_reset();
    fn wlan_open(d: *const Device, own: *const u8, mac: *mut u8) -> i32;
    fn wlan_close();
    fn wlan_poll();
    fn wlan_scan() -> i32;
    fn wlan_join(b: *const Bss) -> i32;
    fn wlan_associated(aid: u16) -> i32;
    fn wlan_authorized() -> i32;
    fn wlan_leave();
    fn wlan_send(p: *const u8, n: u32, cookie: u32) -> i32;
}
struct Frame {
    mpdu: Vec<u8>,
    mhz: u16,
    dbm: i8,
}
#[derive(Default)]
struct Events {
    frames: VecDeque<Frame>,
    scanned: bool,
    acked: u32,
    missed: u32,
    lost: bool,
}
thread_local!(static EVENTS: RefCell<Events> = RefCell::default());
fn events<T>(f: impl FnOnce(&mut Events) -> T) -> T {
    EVENTS.with(|e| f(&mut e.borrow_mut()))
}
#[no_mangle]
extern "C" fn host_frame(p: *const u8, n: u32, mhz: u16, dbm: i8, _decrypted: bool) {
    let mpdu = unsafe { std::slice::from_raw_parts(p, n as usize) }.to_vec();
    events(|e| e.frames.push_back(Frame { mpdu, mhz, dbm }));
}
#[no_mangle]
extern "C" fn host_scan_done(_aborted: bool) {
    events(|e| e.scanned = true)
}
#[no_mangle]
extern "C" fn host_sent(_cookie: u32, ok: bool) {
    events(|e| if ok { e.acked += 1 } else { e.missed += 1 })
}
#[no_mangle]
extern "C" fn host_link_lost(_restart: bool) {
    events(|e| e.lost = true)
}

struct Link {
    up: bool,
    closed: bool,
}
impl Radio for Link {
    fn transmit(&mut self, _: u64, mpdu: &[u8]) -> bool {
        // Ask for the result of handshake frames only.
        let cookie = u32::from(!self.up);
        unsafe { wlan_send(mpdu.as_ptr(), mpdu.len() as u32, cookie) == 0 }
    }
    fn associated(&mut self, _: u64, aid: u16) -> bool {
        println!("associated");
        unsafe { wlan_associated(aid) == 0 }
    }
    fn authorize(&mut self, _: u64) -> bool {
        self.up = true;
        println!("WPA2 handshake complete");
        unsafe { wlan_authorized() == 0 }
    }
    fn close(&mut self, _: u64) {
        self.closed = true
    }
}
fn entropy(out: &mut [u8; 32]) -> Result<(), EntropyError> {
    use std::io::Read;
    std::fs::File::open("/dev/urandom")
        .and_then(|mut f| f.read_exact(out))
        .map_err(|_| EntropyError)
}
fn rates(ies: &[u8]) -> (u32, u32, u8) {
    const ALL: [u8; 12] = [2, 4, 11, 22, 12, 18, 24, 36, 48, 72, 96, 108];
    let (mut basic, mut all, mut dtim, mut p) = (0, 0, 1, ies);
    while p.len() >= 2 && p.len() >= 2 + p[1] as usize {
        let v = &p[2..2 + p[1] as usize];
        match p[0] {
            1 | 50 => {
                for r in v {
                    if let Some(i) = ALL.iter().position(|a| *a == r & 127) {
                        all |= 1 << i;
                        basic |= u32::from(r >> 7) << i;
                    }
                }
            }
            5 if v.len() > 1 => dtim = v[1].max(1),
            _ => {}
        }
        p = &p[2 + p[1] as usize..];
    }
    (basic, all, dtim)
}
fn checksum(parts: &[&[u8]]) -> u16 {
    let bytes: Vec<u8> = parts.concat();
    let mut sum: u32 = bytes
        .chunks(2)
        .map(|c| u32::from(c[0]) << 8 | u32::from(*c.get(1).unwrap_or(&0)))
        .sum();
    while sum >> 16 != 0 {
        sum = (sum & 0xffff) + (sum >> 16)
    }
    !sum as u16
}
fn ipv4(mac: [u8; 6], to: [u8; 6], src: [u8; 4], dst: [u8; 4], proto: u8, body: &[u8]) -> Vec<u8> {
    let mut h = vec![0x45, 0, 0, 0, 0, 1, 0x40, 0, 64, proto, 0, 0];
    h[2..4].copy_from_slice(&((20 + body.len()) as u16).to_be_bytes());
    h.extend_from_slice(&src);
    h.extend_from_slice(&dst);
    let sum = checksum(&[&h]);
    h[10..12].copy_from_slice(&sum.to_be_bytes());
    [&to[..], &mac, &[8, 0], &h, body].concat()
}
fn dhcp(mac: [u8; 6], xid: u32, kind: u8, extra: &[u8]) -> Vec<u8> {
    let mut b = vec![1, 1, 6, 0];
    b.extend_from_slice(&xid.to_be_bytes());
    b.extend_from_slice(&[0; 20]);
    b.extend_from_slice(&mac);
    b.resize(236, 0);
    b.extend_from_slice(&[99, 130, 83, 99, 53, 1, kind, 55, 3, 1, 3, 6]);
    b.extend_from_slice(extra);
    b.push(255);
    b.resize(300, 0);
    let mut u = vec![0, 68, 0, 67, 0, 0, 0, 0];
    u[4..6].copy_from_slice(&((8 + b.len()) as u16).to_be_bytes());
    u.extend_from_slice(&b);
    ipv4(mac, [255; 6], [0; 4], [255; 4], 17, &u)
}
fn option(p: &[u8], code: u8) -> Option<&[u8]> {
    let mut o = p.get(240..)?;
    while o.len() >= 2 && o[0] != 255 {
        if o[0] == 0 {
            o = &o[1..];
            continue;
        }
        let v = o.get(2..2 + o[1] as usize)?;
        if o[0] == code {
            return Some(v);
        }
        o = &o[2 + v.len()..];
    }
    None
}

fn run(config: &str, count: usize) -> Result<(), String> {
    let field = |k: &str| {
        config
            .lines()
            .find_map(|l| l.strip_prefix(k).and_then(|l| l.strip_prefix('=')))
            .map(|v| v.as_bytes().to_vec())
            .ok_or("private file lacks a field")
    };
    let (ssid, password) = (field("ssid")?, field("password")?);
    let poll = || {
        unsafe { wlan_poll() };
        std::thread::sleep(std::time::Duration::from_micros(200))
    };
    // Strongest beacon of the requested network in three passive sweeps.
    let mut best: Option<Frame> = None;
    let mut levels = Vec::new();
    for _ in 0..3 {
        events(|e| e.scanned = false);
        if unsafe { wlan_scan() } != 0 {
            return Err("scan did not start".into());
        }
        let t = Instant::now();
        while !events(|e| e.scanned) {
            poll();
            if t.elapsed().as_secs() > 15 {
                return Err("scan timeout".into());
            }
        }
        while let Some(f) = events(|e| e.frames.pop_front()) {
            if f.mpdu.len() > 36
                && matches!(f.mpdu[0], 0x80 | 0x50)
                && Beacon::parse(u16::from_le_bytes([f.mpdu[34], f.mpdu[35]]), &f.mpdu[36..])
                    .is_some_and(|b| b.ssid == Some(&ssid[..]) && b.security() == WifiSecurity::Wpa2Personal)
            {
                if !levels.contains(&(f.mhz, f.dbm)) {
                    levels.push((f.mhz, f.dbm))
                }
                let wanted = std::env::var("WLAN_MHZ").ok().map_or(true, |m| m == f.mhz.to_string());
                if wanted && best.as_ref().map_or(true, |b| f.dbm > b.dbm) {
                    best = Some(f)
                }
            }
        }
    }
    levels.sort();
    println!("heard (MHz, dBm): {levels:?}");
    let ap = best.ok_or("requested WPA2 network not heard")?;
    println!("network found on {} MHz at {} dBm", ap.mhz, ap.dbm);
    let ies = ap.mpdu[36..].to_vec();
    let beacon = Beacon::parse(u16::from_le_bytes([ap.mpdu[34], ap.mpdu[35]]), &ies).unwrap();
    let (basic, all, dtim) = rates(&ies);
    let peer: [u8; 6] = ap.mpdu[16..22].try_into().unwrap();
    let mut bss = Bss {
        bssid: peer,
        mhz: ap.mhz,
        interval: u16::from_le_bytes([ap.mpdu[32], ap.mpdu[33]]),
        dtim,
        ssid_length: ssid.len() as u8,
        basic,
        rates: all,
        ..Default::default()
    };
    bss.ssid[..ssid.len()].copy_from_slice(&ssid);
    let mac = MAC.with(|m| *m.borrow());
    let r = unsafe { wlan_join(&bss) };
    if r != 0 {
        return Err(format!("join failed with {r}"));
    }
    let start = Instant::now();
    let now = || start.elapsed().as_millis() as u64;
    let mut link = Link { up: false, closed: false };
    let target = Target {
        station: mac,
        peer,
        ssid: &ssid,
        beacon: &beacon,
        radio: Capabilities { ofdm_only: ap.mhz > 3000, ..Default::default() },
    };
    let mut worker = Worker::start(target, &password, entropy as fn(&mut [u8; 32]) -> _, 1, now(), &mut link)
        .map_err(|e| format!("station {e:?}"))?;
    let xid = 0x616e_794f;
    let (mut sent, mut step, mut own, mut server, mut gateway) = (0u64, 0, [0u8; 4], [0u8; 4], [0u8; 4]);
    let mut gateway_mac = None;
    let (mut echoes, mut replies, mut intact) = (0usize, 0usize, 0usize);
    let mut scratch = [0u8; 2400];
    let result = loop {
        poll();
        let mut packets = Vec::new();
        while let Some(f) = events(|e| e.frames.pop_front()) {
            let mut mpdu = f.mpdu;
            if mpdu.len() >= 26 && mpdu[10..16] == peer && matches!(mpdu[0], 0xa0 | 0xb0 | 0x10 | 0xc0) {
                let at = match mpdu[0] { 0xb0 => 28, 0x10 => 26, _ => 24 };
                let code = mpdu.get(at..at + 2).map_or(0, |c| u16::from_le_bytes([c[0], c[1]]));
                let for_us = mpdu[4..10] == mac || mpdu[4] & 1 != 0;
                if for_us {
                    println!("{} ms: management {:#x} code {code}", now(), mpdu[0]);
                }
            } else if std::env::var_os("WLAN_VERBOSE").is_some() && mpdu.len() >= 24 && mpdu[10..16] == peer && mpdu[0] & 12 == 8 && mpdu[4..10] == mac {
                println!("{} ms: data {:#x}/{:#x} {} bytes", now(), mpdu[0], mpdu[1], mpdu.len());
            }
            let mut ethernet = [0u8; 1600];
            match worker.receive(1, now(), &mut mpdu, &mut ethernet, &mut link) {
                Ok(n) if n > 0 => packets.push(ethernet[..n].to_vec()),
                Ok(_) => {}
                Err(e) => return Err(format!("station stopped: {e:?}")),
            }
        }
        let stopped = worker.tick(now(), &mut link).is_err();
        if stopped || link.closed || events(|e| e.lost) {
            let who = if events(|e| e.lost) { "driver" } else { "station" };
            break Err(format!("link lost after {} ms, ended by {who}, {} handshake frames acknowledged, {} not", now(), events(|e| e.acked), events(|e| e.missed)));
        }
        if !worker.ready() {
            if now() > 12_000 {
                break Err("association timeout".to_string());
            }
            continue;
        }
        for p in packets {
            if p.len() >= 42 && p[12..14] == [8, 6] && p[20..22] == [0, 2] && p[28..32] == gateway && gateway_mac.is_none() {
                gateway_mac = Some(<[u8; 6]>::try_from(&p[22..28]).unwrap());
                println!("gateway answers ARP");
                step = 4;
                sent = 0;
            }
            if p.len() < 42 || p[12..14] != [8, 0] {
                continue;
            }
            let body = &p[14 + usize::from(p[14] & 15) * 4..];
            if p[23] == 17 && body.len() > 248 && body[2..4] == [0, 68] && body[12..16] == u32::to_be_bytes(xid) {
                match option(&body[8..], 53) {
                    Some([2]) if step == 1 => {
                        own.copy_from_slice(&body[24..28]);
                        if let Some(s) = option(&body[8..], 54) {
                            server.copy_from_slice(&s[..4])
                        }
                        println!("DHCP offer received");
                        step = 2;
                        sent = 0;
                    }
                    Some([5]) if step == 2 => {
                        gateway.copy_from_slice(&option(&body[8..], 3).ok_or("lease without router")?[..4]);
                        println!("DHCP lease obtained");
                        step = 3;
                        sent = 0;
                    }
                    _ => {}
                }
            }
            if p[23] == 1 && body.len() >= 8 && body[0] == 0 && body[4..6] == [0x61, 0x4f] {
                replies += 1;
                let seq = u16::from_be_bytes([body[6], body[7]]);
                let expect: Vec<u8> = (0..usize::from(seq) * 7 % 1400).map(|i| (i as u8) ^ seq as u8).collect();
                intact += usize::from(body.get(8..8 + expect.len()) == Some(&expect[..]));
            }
        }
        if step == 0 {
            step = 1
        }
        let wait = if step >= 4 { 4 } else { 1000 };
        if sent != 0 && now() - sent < wait {
            continue;
        }
        sent = now();
        let packet = match step {
            1 => dhcp(mac, xid, 1, &[]),
            2 => dhcp(mac, xid, 3, &[&[50, 4][..], &own, &[54, 4], &server].concat()),
            3 => [&[255; 6][..], &mac, &[8, 6, 0, 1, 8, 0, 6, 4, 0, 1], &mac, &own, &[0; 6], &gateway].concat(),
            _ if echoes < count => {
                echoes += 1;
                let mut b = vec![8, 0, 0, 0, 0x61, 0x4f];
                b.extend_from_slice(&(echoes as u16).to_be_bytes());
                b.extend((0..echoes * 7 % 1400).map(|i| (i as u8) ^ echoes as u8));
                let sum = checksum(&[&b]);
                b[2..4].copy_from_slice(&sum.to_be_bytes());
                ipv4(mac, gateway_mac.unwrap(), own, gateway, 1, &b)
            }
            _ => {
                step += 1;
                if step > 200 {
                    println!("echo: {echoes} sent, {replies} answered, {intact} byte-exact");
                    break if intact * 100 >= echoes * 95 { Ok(()) } else { Err("too many lost packets".into()) };
                }
                continue;
            }
        };
        if !worker.send(1, &packet, &mut scratch, &mut link) {
            break Err("send refused".into());
        }
        if step < 4 && now() > 30_000 {
            break Err(format!("no progress at network step {step}"));
        }
    };
    worker.disconnect(&mut link);
    unsafe { wlan_leave() };
    result
}
thread_local!(static MAC: RefCell<[u8; 6]> = RefCell::default());

fn main() {
    let a: Vec<String> = std::env::args().collect();
    if a.len() < 5 {
        eprintln!("usage: wlan-station BDF GROUP FIRMWARE_DIR PRIVATE_FILE [echoes] [rounds]");
        std::process::exit(2)
    }
    let c = |s: &str| CString::new(s).unwrap();
    // The host side keeps the firmware path for the whole run.
    let text = [c(&a[1]), c(&a[2]), c(&a[3])];
    let config = std::fs::read_to_string(&a[4]).expect("private file");
    let count = a.get(5).and_then(|v| v.parse().ok()).unwrap_or(200);
    let rounds = a.get(6).and_then(|v| v.parse().ok()).unwrap_or(1);
    let mut d = Device::default();
    let mut mac = [0; 6];
    let mut code = 0;
    unsafe {
        if vfio_open(text[0].as_ptr(), text[1].as_ptr(), text[2].as_ptr(), &mut d) != 0 {
            std::process::exit(2)
        }
        let r = wlan_open(&d, std::ptr::null(), mac.as_mut_ptr());
        println!("driver start {r}");
        if r != 0 {
            std::process::exit(1)
        }
    }
    MAC.with(|m| *m.borrow_mut() = mac);
    for round in 1..=rounds {
        events(|e| *e = Events::default());
        match run(&config, count) {
            Ok(()) => println!("PASS round {round}"),
            Err(e) => {
                println!("FAIL round {round}: {e}");
                unsafe { wlan_leave() };
                code = 1
            }
        }
    }
    unsafe {
        wlan_close();
        vfio_reset()
    }
    std::process::exit(code)
}
