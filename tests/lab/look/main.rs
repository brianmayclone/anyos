//! Test only. Works the desktop of a computer without a screen, a keyboard
//! or a person: connects to the VNC server of the same computer, follows the
//! steps in `STEPS` and saves pictures of the screen in `/System/logs`.
//! It never connects to another computer.
#![no_std]
#![no_main]

use anyos_std::{format, fs, ipc, net, process, println, sys, vec, String, Vec};
use libconf_schema::{manifest, RegistryScope, ServiceSchema};

#[path = "../../../system/daemons/vncd/src/des.rs"]
#[allow(dead_code)]
mod des;
anyos_std::entry!(main);

/// One step per line: `wait MS`, `shot NAME`, `whole`, `click X Y`, `double X Y`,
/// `move X Y`, `drag X Y X Y`, `key NAME`, `text WORDS`, `secret` (the
/// password of the account). `c+10` counts from the middle of the screen,
/// `e-10` from its right or lower edge.
const STEPS: &str = "/System/lablook.txt";
/// Lines: password for VNC (8 characters) and of the account root
const SECRET: &str = "/System/lablook.pw";
const PORT: u16 = 5900;

struct Screen {
    sock: u32,
    width: usize,
    height: usize,
    pixels: Vec<u32>,
    updates: u32,
}

fn tell(service: &str, order: &[u8]) -> bool {
    let pipe = ipc::pipe_open(service);
    pipe != 0 && pipe != u32::MAX && ipc::pipe_write(pipe, order) as usize == order.len()
}

/// Let root in over VNC, or stop the service. `svc start vncd` comes before.
fn serve(password: Option<&str>) -> bool {
    let spec = manifest("services/vncd", RegistryScope::System, 2, &[], &[], &[]);
    let schema = ServiceSchema::new("lablook", &spec);
    let on = password.is_some();
    schema.write_string("config/password", password.unwrap_or("")).is_ok()
        && schema.write_string("config/allowed_users_csv", if on { "root" } else { "" }).is_ok()
        && schema.write_bool("config/allow_root", on).is_ok()
        && schema.write_bool("config/accept_connections", on).is_ok()
        && tell("vncd", if on { b"reload\n" } else { b"stop\n" })
}

impl Screen {
    fn read(&self, out: &mut [u8]) -> Option<()> {
        let (mut done, started) = (0, sys::uptime_ms());
        while done < out.len() {
            match net::tcp_recv(self.sock, &mut out[done..]) {
                0 => return None,
                u32::MAX if sys::uptime_ms().wrapping_sub(started) > 20_000 => return None,
                u32::MAX => process::sleep(5),
                n => done += n as usize,
            }
        }
        Some(())
    }

    fn array<const N: usize>(&self) -> Option<[u8; N]> {
        let mut out = [0; N];
        self.read(&mut out).map(|_| out)
    }

    fn send(&self, mut data: &[u8]) -> Option<()> {
        while !data.is_empty() {
            match net::tcp_send(self.sock, data) {
                0 | u32::MAX => return None,
                n => data = &data[(n as usize).min(data.len())..],
            }
        }
        Some(())
    }

    fn open(password: &str, stage: &mut &str) -> Option<Screen> {
        *stage = "nobody listens";
        let sock = net::tcp_connect(&[127, 0, 0, 1], PORT, 3000);
        if sock == u32::MAX {
            return None;
        }
        *stage = "handshake";
        let mut s = Screen { sock, width: 0, height: 0, pixels: Vec::new(), updates: 0 };
        s.array::<12>()?;
        s.send(b"RFB 003.008\n")?;
        let [count] = s.array::<1>()?;
        s.read(&mut vec![0; count as usize])?;
        s.send(&[2])?;
        let mut challenge = s.array::<16>()?;
        let mut key = [0; 8];
        for (to, from) in key.iter_mut().zip(password.bytes()) {
            *to = from;
        }
        des::vnc_encrypt_challenge(&key, &mut challenge);
        s.send(&challenge)?;
        if s.array::<4>()? != [0; 4] {
            *stage = "password refused";
            return None;
        }
        s.send(&[1])?;
        let head = s.array::<24>()?;
        s.width = u16::from_be_bytes([head[0], head[1]]) as usize;
        s.height = u16::from_be_bytes([head[2], head[3]]) as usize;
        s.read(&mut vec![0; u32::from_be_bytes([head[20], head[21], head[22], head[23]]) as usize])?;
        s.pixels = vec![0; s.width * s.height];
        s.ask(false)?;
        Some(s)
    }

    fn ask(&self, changes: bool) -> Option<()> {
        let (w, h) = ((self.width as u16).to_be_bytes(), (self.height as u16).to_be_bytes());
        self.send(&[3, changes as u8, 0, 0, 0, 0, w[0], w[1], h[0], h[1]])
    }

    fn rectangle(&mut self) -> Option<()> {
        let h = self.array::<12>()?;
        let at = |i: usize| u16::from_be_bytes([h[i], h[i + 1]]) as usize;
        let (x, y, w, rows) = (at(0), at(2), at(4), at(6));
        if x + w > self.width || y + rows > self.height {
            return None;
        }
        let kind = u32::from_be_bytes([h[8], h[9], h[10], h[11]]);
        let mut line = vec![0u8; w * 4];
        let color = match kind {
            0 => None,
            2 => {
                let solid = self.array::<8>()?;
                if solid[..4] != [0; 4] {
                    return None;
                }
                Some(u32::from_le_bytes([solid[4], solid[5], solid[6], solid[7]]))
            }
            _ => return None,
        };
        for row in y..y + rows {
            if color.is_none() {
                self.read(&mut line)?;
            }
            let start = row * self.width + x;
            for (to, from) in self.pixels[start..start + w].iter_mut().zip(line.chunks_exact(4)) {
                *to = color.unwrap_or_else(|| u32::from_le_bytes([from[0], from[1], from[2], from[3]]));
            }
        }
        Some(())
    }

    /// Follow the screen for a while.
    fn follow(&mut self, ms: u32) -> Option<()> {
        let started = sys::uptime_ms();
        while sys::uptime_ms().wrapping_sub(started) < ms {
            match net::tcp_recv_available(self.sock) {
                0 => process::sleep(10),
                n if n >= u32::MAX - 1 => return None,
                _ => match self.array::<1>()? {
                    [0] => {
                        let h = self.array::<3>()?;
                        for _ in 0..u16::from_be_bytes([h[1], h[2]]) {
                            self.rectangle()?;
                        }
                        self.updates += 1;
                        self.ask(true)?;
                    }
                    [3] => {
                        let h = self.array::<7>()?;
                        let n = u32::from_be_bytes([h[3], h[4], h[5], h[6]]) as usize;
                        self.read(&mut vec![0; n.min(1 << 20)])?;
                    }
                    [2] => {}
                    _ => return None,
                },
            }
        }
        Some(())
    }

    fn key(&mut self, sym: u32) -> Option<()> {
        for down in [1, 0] {
            let s = sym.to_be_bytes();
            self.send(&[4, down, 0, 0, s[0], s[1], s[2], s[3]])?;
            self.follow(40)?;
        }
        Some(())
    }

    fn text(&mut self, text: &str) -> Option<()> {
        text.bytes().try_for_each(|c| self.key(c as u32))
    }

    fn pointer(&mut self, x: usize, y: usize, button: u8) -> Option<()> {
        let (x, y) = ((x as u16).to_be_bytes(), (y as u16).to_be_bytes());
        self.send(&[5, button, x[0], x[1], y[0], y[1]])?;
        self.follow(80)
    }

    /// A picture as BMP, the first row on top
    fn save(&self, name: &str) -> bool {
        let size = self.pixels.len() * 4;
        let mut file = Vec::with_capacity(54 + size);
        file.extend_from_slice(b"BM");
        for n in [54 + size as u32, 0, 54, 40, self.width as u32, (self.height as u32).wrapping_neg(),
                  32 << 16 | 1, 0, size as u32, 2835, 2835, 0, 0] {
            file.extend_from_slice(&n.to_le_bytes());
        }
        for p in &self.pixels {
            file.extend_from_slice(&(p | 0xff00_0000).to_le_bytes());
        }
        fs::write_bytes(&format!("/System/logs/look-{}.bmp", name), &file).is_ok()
    }
}

/// `120`, `c+10` or `e-10` as a place on the screen
fn place(text: &str, size: usize) -> Option<usize> {
    let from = |start: usize, rest: &str| {
        let n = if rest.is_empty() { 0 } else { rest.trim_start_matches('+').parse::<i32>().ok()? };
        usize::try_from(start as i32 + n).ok().filter(|p| *p < size)
    };
    match text.as_bytes().first()? {
        b'c' => from(size / 2, &text[1..]),
        b'e' => from(size, &text[1..]),
        _ => from(0, text),
    }
}

fn step(s: &mut Screen, line: &str, secret: &str) -> Option<bool> {
    let (word, rest) = line.split_once(' ').unwrap_or((line, ""));
    Some(match word {
        "wait" => {
            s.follow(rest.parse().ok()?)?;
            true
        }
        "shot" => s.save(rest),
        // The whole screen once more, to tell faults of the screen from faults of the way here
        "whole" => {
            s.ask(false)?;
            s.follow(2500)?;
            true
        }
        "text" => s.text(rest).is_some(),
        // Never into a window of somebody who is signed in
        "secret" => process::desktop_session().is_none() && s.text(secret).is_some(),
        "key" => {
            s.key(match rest {
                "enter" => 0xff0d,
                "tab" => 0xff09,
                "esc" => 0xff1b,
                "up" => 0xff52,
                "down" => 0xff54,
                _ => return Some(false),
            })?;
            true
        }
        "click" | "double" | "move" => {
            let (x, y) = rest.split_once(' ')?;
            let (x, y) = (place(x, s.width)?, place(y, s.height)?);
            s.pointer(x, y, 0)?;
            for _ in 0..["move", "click", "double"].iter().position(|w| *w == word)? {
                s.pointer(x, y, 1)?;
                s.pointer(x, y, 0)?;
            }
            true
        }
        "drag" => {
            let at: Vec<&str> = rest.split(' ').collect();
            let [x, y, to_x, to_y] = at[..] else { return Some(false) };
            let (x, y) = (place(x, s.width)?, place(y, s.height)?);
            let (to_x, to_y) = (place(to_x, s.width)?, place(to_y, s.height)?);
            s.pointer(x, y, 0)?;
            for n in 0..=20 {
                s.pointer((x * (20 - n) + to_x * n) / 20, (y * (20 - n) + to_y * n) / 20, 1)?;
            }
            s.pointer(to_x, to_y, 0)?;
            true
        }
        _ => false,
    })
}

fn work(log: &mut String) -> Option<()> {
    log.push_str("secrets and steps\n");
    let secrets = fs::read_to_string(SECRET).ok()?;
    let mut lines = secrets.lines();
    let (vnc, account) = (lines.next()?, lines.next()?);
    let steps = fs::read_to_string(STEPS).ok()?;
    if !serve(Some(vnc)) {
        log.push_str("VNC could not be set up\n");
        return None;
    }
    let mut stage = "";
    let screen = (0..30).find_map(|_| {
        process::sleep(2000);
        Screen::open(vnc, &mut stage)
    });
    let Some(mut screen) = screen else {
        log.push_str(&format!("no connection: {}\n", stage));
        return None;
    };
    log.push_str(&format!("connected, screen {}x{}\n", screen.width, screen.height));
    if process::desktop_session().is_some() {
        log.push_str("somebody is signed in\n");
        return None;
    }
    // The question of the VNC server itself
    screen.text("root")?;
    screen.key(0xff09)?;
    screen.text(account)?;
    screen.key(0xff0d)?;
    screen.follow(3000)?;
    for line in steps.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
        let done = step(&mut screen, line, account);
        log.push_str(&format!("{} {} (updates {}, session {})\n",
            if done == Some(true) { "ok  " } else { "FAIL" }, line, screen.updates,
            process::desktop_session().is_some()));
        let _ = fs::write_bytes("/System/logs/lablook.txt", log.as_bytes());
        done?;
    }
    net::tcp_close(screen.sock);
    Some(())
}

fn main() {
    if process::getuid() != 0 {
        return;
    }
    // Once per result: a service or a schedule may start this again
    if fs::read_to_string("/System/logs/lablook.txt").is_ok() {
        return;
    }
    if fs::read_to_string("/System/lablook.service").is_ok() {
        process::sleep(25_000);
        process::waitpid(process::spawn("/System/bin/svc", "/System/bin/svc start vncd"));
        process::sleep(3_000);
    }
    let mut log = String::new();
    let done = work(&mut log).is_some();
    let off = serve(None);
    log.push_str(&format!("VNC off: {}\nLOOK {}\n", off, if done { "END" } else { "FAILED" }));
    let _ = fs::write_bytes("/System/logs/lablook.txt", log.as_bytes());
    println!("lablook: {}", if done { "OK" } else { "FAILED" });
}
