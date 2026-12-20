//! Bounded mounted-drive throughput test. Results include filesystem/cache effects.
use crate::util::{self, Lock, Pool};
use anyos_std::{format, String};
use core::sync::atomic::{AtomicBool, Ordering};
#[path = "speed_rules.rs"]
pub mod rules;
pub const LIMIT: u64 = 32 * 1024 * 1024;
static CANCEL: AtomicBool = AtomicBool::new(false);
pub struct State {
    pub running: bool,
    pub baseline_ms: u32,
    pub loaded_ms: u32,
    pub ping_baseline_us: u32,
    pub ping_loaded_us: u32,
    pub ping_sent: u32,
    pub ping_lost: u32,
    pub bytes: u64,
    pub read_bytes: u64,
    pub write_ok: bool,
    pub read_ok: bool,
    pub write_ms: u32,
    pub read_ms: u32,
    pub message: String,
    path: String,
}
pub static STATE: Lock<State> = Lock::new(State {
    running: false,
    baseline_ms: 0,
    loaded_ms: 0,
    ping_baseline_us: u32::MAX,
    ping_loaded_us: u32::MAX,
    ping_sent: 0,
    ping_lost: 0,
    bytes: 0,
    read_bytes: 0,
    write_ok: false,
    read_ok: false,
    write_ms: 0,
    read_ms: 0,
    message: String::new(),
    path: String::new(),
});
pub fn cancel() {
    CANCEL.store(true, Ordering::Release);
}
pub fn start(pool: &mut Pool, directory: &str) -> Result<(), &'static str> {
    if directory.is_empty()
        || !directory.starts_with('/')
        || directory.contains('\0')
        || directory.len() > 200
    {
        return Err("Absoluten Ordnerpfad eingeben");
    }
    let mut s = STATE.lock();
    if s.running {
        return Err("Messung läuft bereits");
    }
    // A fresh private directory prevents truncating any existing user file.
    let path = format!(
        "{}/.anysonar-speed-{}",
        directory.trim_end_matches('/'),
        util::now_ms()
    );
    s.path = path;
    s.running = true;
    s.baseline_ms = 0;
    s.loaded_ms = 0;
    s.ping_baseline_us = u32::MAX;
    s.ping_loaded_us = u32::MAX;
    s.ping_sent = 0;
    s.ping_lost = 0;
    s.bytes = 0;
    s.read_bytes = 0;
    s.write_ok = false;
    s.read_ok = false;
    s.write_ms = 0;
    s.read_ms = 0;
    s.message = String::from("Schreiben: 32 MiB");
    CANCEL.store(false, Ordering::Release);
    drop(s);
    if !pool.spawn(run, "sonar-speed") {
        let mut s = STATE.lock();
        s.running = false;
        return Err("Worker konnte nicht starten");
    }
    Ok(())
}
fn run() {
    let dir = STATE.lock().path.clone();
    if anyos_std::fs::mkdir(&dir) != 0 {
        let mut s = STATE.lock();
        s.running = false;
        s.message = String::from("Testordner konnte nicht angelegt werden");
        return;
    }
    let path = format!("{}/payload", dir);
    let error = measure(&path);
    let removed = anyos_std::fs::unlink(&path);
    let dir_removed = anyos_std::fs::unlink(&dir);
    let mut s = STATE.lock();
    s.running = false;
    s.message = String::from(if removed != 0 || dir_removed != 0 {
        "Testdatei konnte nicht entfernt werden; Testordner prüfen"
    } else if CANCEL.load(Ordering::Acquire) {
        "Abgebrochen; Testdatei entfernt"
    } else if let Some(e) = error {
        e
    } else {
        "Fertig; Dateisystem- und Cache-Durchsatz, keine reine Leitungsmessung"
    });
    drop(s);
    save_history();
}
fn measure(path: &str) -> Option<&'static str> {
    use anyos_std::fs;
    let fd = fs::open(path, fs::O_WRITE | fs::O_CREATE | fs::O_TRUNC);
    if fd == u32::MAX {
        return Some("Testdatei konnte nicht geöffnet werden");
    }
    let block = [0xA7u8; 16384];
    let start = util::now_ms();
    let mut total = 0;
    while total < LIMIT
        && !CANCEL.load(Ordering::Acquire)
        && util::now_ms().wrapping_sub(start) < 30000
    {
        let n = fs::write(fd, &block);
        if n == 0 || n == u32::MAX || n as usize > block.len() {
            fs::close(fd);
            return Some("Schreibfehler");
        }
        total += n as u64;
        STATE.lock().bytes = total;
    }
    fs::close(fd);
    STATE.lock().write_ms = util::now_ms().wrapping_sub(start).max(1);
    if total < LIMIT {
        return Some("Schreibmessung unvollständig oder Zeitlimit erreicht");
    }
    STATE.lock().write_ok = true;
    STATE.lock().message = String::from("Lesen: 32 MiB");
    let fd = fs::open(path, 0);
    if fd == u32::MAX {
        return Some("Lesetest konnte nicht starten");
    }
    let start = util::now_ms();
    let mut got = 0;
    let mut buf = [0u8; 16384];
    while got < total
        && !CANCEL.load(Ordering::Acquire)
        && util::now_ms().wrapping_sub(start) < 30000
    {
        let n = fs::read(fd, &mut buf);
        if n == 0 || n == u32::MAX || n as usize > buf.len() {
            break;
        }
        got += n as u64;
        STATE.lock().read_bytes = got;
    }
    fs::close(fd);
    STATE.lock().read_ms = util::now_ms().wrapping_sub(start).max(1);
    if got != total {
        Some("Lesemessung unvollständig oder Zeitlimit erreicht")
    } else {
        STATE.lock().read_ok = true;
        None
    }
}
pub use rules::rate;

/// Explicit peer endpoint. Both directions transfer a bounded 32 MiB payload.
pub fn peer_start(
    pool: &mut Pool,
    host: &str,
    port: u16,
    server: bool,
) -> Result<(), &'static str> {
    if port < 1024 {
        return Err("Testport muss mindestens 1024 sein");
    }
    let mut s = STATE.lock();
    if s.running {
        return Err("Messung läuft bereits");
    }
    s.running = true;
    s.baseline_ms = 0;
    s.loaded_ms = 0;
    s.ping_baseline_us = u32::MAX;
    s.ping_loaded_us = u32::MAX;
    s.ping_sent = 0;
    s.ping_lost = 0;
    s.bytes = 0;
    s.read_bytes = 0;
    s.write_ok = false;
    s.read_ok = false;
    s.write_ms = 0;
    s.read_ms = 0;
    s.path = format!(
        "{}|{}|{}",
        if server { "server" } else { "client" },
        host,
        port
    );
    s.message = String::from(if server {
        "Warte bis zu 30 Sekunden auf Gegenstelle"
    } else {
        "Verbinde Gegenstelle"
    });
    CANCEL.store(false, Ordering::Release);
    drop(s);
    if !pool.spawn(peer_run, "sonar-speed-peer") {
        STATE.lock().running = false;
        return Err("Worker konnte nicht starten");
    }
    Ok(())
}
fn peer_run() {
    let spec = STATE.lock().path.clone();
    let mut parts = spec.split('|');
    let server = parts.next() == Some("server");
    let host = parts.next().unwrap_or("");
    let port = parts.next().and_then(|p| p.parse().ok()).unwrap_or(5202);
    let mut sockets = anyos_std::Vec::new();
    if server {
        let listener = anyos_std::net::tcp_listen(port, 4);
        if listener == u32::MAX {
            finish_peer("Testport kann nicht geöffnet werden");
            return;
        }
        let begin = util::now_ms();
        while sockets.len() < 4
            && util::now_ms().wrapping_sub(begin) < 30000
            && !CANCEL.load(Ordering::Acquire)
        {
            let (fd, _, _) = anyos_std::net::tcp_accept_nowait(listener);
            if fd != 0 && fd != u32::MAX {
                sockets.push(fd);
            } else {
                util::sleep(5);
            }
        }
        anyos_std::net::tcp_close(listener);
    } else {
        if let Ok(target) = util::resolve_target(host) {
            for _ in 0..4 {
                let fd = util::connect_ip(target.ip, port, 2000);
                if fd != u32::MAX {
                    sockets.push(fd);
                }
            }
        }
    }
    let mut ok = sockets.len() == 4;
    for fd in &sockets {
        ok = ok && greeting(*fd, server);
    }
    if ok {
        ok = multi_transfer(&sockets, !server, 65536, false)
            && multi_transfer(&sockets, server, 65536, false)
            && multi_transfer(&sockets, !server, LIMIT, true)
            && multi_transfer(&sockets, server, LIMIT, true);
    }
    for fd in sockets {
        anyos_std::net::tcp_close(fd);
    }
    finish_peer(if CANCEL.load(Ordering::Acquire) {
        "Abgebrochen"
    } else if ok {
        "LAN-Messung mit 4 Streams abgeschlossen"
    } else {
        "Gegenstelle, Protokoll oder Zeitlimit prüfen"
    });
}
fn multi_transfer(sockets: &[u32], send: bool, limit: u64, record: bool) -> bool {
    let start = util::now_ms();
    let mut counts = anyos_std::vec![0u64;sockets.len()];
    let mut buf = [0xA7; 16384];
    let mut failed = false;
    while counts.iter().any(|n| *n < limit)
        && util::now_ms().wrapping_sub(start) < 30000
        && !CANCEL.load(Ordering::Acquire)
        && !failed
    {
        let mut progress = false;
        for (index, fd) in sockets.iter().enumerate() {
            let count = counts[index];
            if count == limit {
                continue;
            }
            let size = (limit - count).min(buf.len() as u64) as usize;
            let n = if send {
                anyos_std::net::tcp_send(*fd, &buf[..size])
            } else {
                let available = anyos_std::net::tcp_recv_available(*fd);
                if available >= u32::MAX - 1 {
                    failed = true;
                    break;
                }
                if available == 0 {
                    continue;
                }
                anyos_std::net::tcp_recv(*fd, &mut buf[..size])
            };
            if n as usize > size {
                failed = true;
                break;
            }
            progress |= n > 0;
            counts[index] += n as u64;
        }
        if !progress {
            util::sleep(1);
        }
    }
    let ok = !failed && counts.iter().all(|n| *n == limit);
    if record {
        let mut s = STATE.lock();
        let bytes = counts.iter().sum();
        let elapsed = util::now_ms().wrapping_sub(start).max(1);
        if send {
            s.bytes = bytes;
            s.write_ms = elapsed;
            s.write_ok = ok;
        } else {
            s.read_bytes = bytes;
            s.read_ms = elapsed;
            s.read_ok = ok;
        }
    }
    ok
}

fn finish_peer(message: &str) {
    let mut s = STATE.lock();
    s.running = false;
    s.message = String::from(message);
    drop(s);
    save_history();
}
/// Test an explicit plain HTTP endpoint. Caller must obtain consent before starting.
/// GET must return an unencoded payload and POST must consume the uploaded body.
pub fn http_start(pool: &mut Pool, url: &str) -> Result<(), &'static str> {
    let rest = url
        .strip_prefix("http://")
        .ok_or("Mess-Endpunkt als http://host:port/pfad angeben")?;
    if rest.is_empty() || rest.contains(['\r', '\n', '\0', '@', '|']) {
        return Err("Ungültiger Mess-Endpunkt");
    }
    let mut s = STATE.lock();
    if s.running {
        return Err("Messung läuft bereits");
    }
    s.running = true;
    s.baseline_ms = 0;
    s.loaded_ms = 0;
    s.ping_baseline_us = u32::MAX;
    s.ping_loaded_us = u32::MAX;
    s.ping_sent = 0;
    s.ping_lost = 0;
    s.path = String::from(rest);
    s.bytes = 0;
    s.read_bytes = 0;
    s.write_ms = 0;
    s.read_ms = 0;
    s.write_ok = false;
    s.read_ok = false;
    s.message = String::from("HTTP-Messung zum gewählten Endpunkt");
    CANCEL.store(false, Ordering::Release);
    drop(s);
    if !pool.spawn(http_run, "sonar-speed-http") {
        STATE.lock().running = false;
        return Err("Worker konnte nicht starten");
    }
    Ok(())
}
fn http_run() {
    let endpoint = STATE.lock().path.clone();
    let (authority, path) = endpoint.split_once('/').unwrap_or((&endpoint, ""));
    let (host, port) = authority
        .rsplit_once(':')
        .and_then(|(h, p)| p.parse::<u16>().ok().map(|p| (h, p)))
        .unwrap_or((authority, 80));
    let target = match util::resolve_target(host) {
        Ok(t) => t,
        Err(_) => {
            finish_peer("Mess-Endpunkt nicht auflösbar");
            return;
        }
    };
    let baseline_start = util::now_ms();
    let fd = util::connect_ip(target.ip, port, 2000);
    STATE.lock().baseline_ms = util::now_ms().wrapping_sub(baseline_start);
    if fd == u32::MAX {
        finish_peer("Mess-Endpunkt nicht erreichbar");
        return;
    }
    let request = format!(
        "GET /{} HTTP/1.0\r\nHost: {}\r\nAccept-Encoding: identity\r\nConnection: close\r\n\r\n",
        path, authority
    );
    anyos_std::net::tcp_close(fd);
    let sampler = ping_start(target.ip);
    let (ok, total, elapsed) = parallel_download(target.ip, port, &request);
    let body = ok;
    {
        let mut s = STATE.lock();
        s.read_bytes = total;
        s.read_ms = elapsed;
        s.read_ok = ok && total > 0;
    }
    if !ok || !body || total == 0 {
        ping_stop(sampler);
        finish_peer("HTTP-Download fehlgeschlagen (Status/Header/Timeout)");
        return;
    }
    let uploaded = parallel_upload(target.ip, port, authority, path);
    ping_stop(sampler);
    finish_peer(if uploaded {
        "HTTP-Download und bestätigter Upload abgeschlossen"
    } else {
        "HTTP-Upload unvollständig oder nicht bestätigt"
    });
}

pub fn save_history() {
    use anyos_std::json::Value;
    let s = STATE.lock();
    let mut item = Value::new_object();
    item.set("time", crate::port_history::now().as_str().into());
    item.set("target", s.path.as_str().into());
    item.set(
        "network",
        crate::store::network_key(&crate::util::net_cfg())
            .as_str()
            .into(),
    );
    item.set("baseline_ms", (s.baseline_ms as i64).into());
    item.set("loaded_ms", (s.loaded_ms as i64).into());
    item.set("upload_bps", (rate(s.bytes, s.write_ms) as i64).into());
    item.set(
        "download_bps",
        (rate(s.read_bytes, s.read_ms) as i64).into(),
    );
    item.set("icmp_baseline_us", (s.ping_baseline_us as i64).into());
    item.set("icmp_loaded_us", (s.ping_loaded_us as i64).into());
    item.set("icmp_sent", (s.ping_sent as i64).into());
    item.set("icmp_lost", (s.ping_lost as i64).into());
    item.set("upload_complete", s.write_ok.into());
    item.set("download_complete", s.read_ok.into());
    drop(s);
    let old = crate::store::section("speed_history");
    let mut list = Value::new_array();
    if let Some(items) = old.as_array() {
        for v in items.iter().skip(items.len().saturating_sub(63)) {
            list.push(v.clone());
        }
    }
    list.push(item);
    crate::store::set_section("speed_history", list);
}

fn greeting(fd: u32, server: bool) -> bool {
    fn receive(fd: u32) -> bool {
        let begin = util::now_ms();
        let mut buf = [0u8; 8];
        let mut got = 0;
        while got < 8
            && util::now_ms().wrapping_sub(begin) < 2000
            && !CANCEL.load(Ordering::Acquire)
        {
            let avail = anyos_std::net::tcp_recv_available(fd);
            if avail >= u32::MAX - 1 {
                return false;
            }
            if avail == 0 {
                util::sleep(2);
                continue;
            }
            let n = anyos_std::net::tcp_recv(fd, &mut buf[got..]) as usize;
            if n == 0 || n > 8 - got {
                return false;
            }
            got += n;
        }
        rules::greeting_valid(&buf) && got == 8
    }
    fn send(fd: u32) -> bool {
        let mut sent = 0;
        let begin = util::now_ms();
        while sent < 8
            && util::now_ms().wrapping_sub(begin) < 2000
            && !CANCEL.load(Ordering::Acquire)
        {
            let n = anyos_std::net::tcp_send(fd, &rules::GREETING[sent..]) as usize;
            if n > 8 - sent {
                return false;
            }
            if n == 0 {
                util::sleep(2);
                continue;
            }
            sent += n;
        }
        sent == 8
    }
    if server {
        receive(fd) && send(fd)
    } else {
        send(fd) && receive(fd)
    }
}

fn parallel_download(ip: core::net::IpAddr, port: u16, request: &str) -> (bool, u64, u32) {
    struct Stream {
        fd: u32,
        header: anyos_std::Vec<u8>,
        body: bool,
        bytes: u64,
        expected: Option<u64>,
        done: bool,
        valid: bool,
    }
    let mut streams = anyos_std::Vec::new();
    for _ in 0..4 {
        if CANCEL.load(Ordering::Acquire) {
            break;
        }
        let fd = util::connect_ip(ip, port, 2000);
        if fd == u32::MAX {
            continue;
        }
        let mut sent = 0;
        let send_start = util::now_ms();
        while sent < request.len()
            && util::now_ms().wrapping_sub(send_start) < 2000
            && !CANCEL.load(Ordering::Acquire)
        {
            let n = anyos_std::net::tcp_send(fd, &request.as_bytes()[sent..]) as usize;
            if n > request.len() - sent {
                break;
            }
            if n == 0 {
                util::sleep(2);
                continue;
            }
            sent += n;
        }
        if sent != request.len() {
            anyos_std::net::tcp_close(fd);
            continue;
        }
        streams.push(Stream {
            fd,
            header: anyos_std::Vec::new(),
            body: false,
            bytes: 0,
            expected: None,
            done: false,
            valid: true,
        });
    }
    let start = util::now_ms();
    let mut total = 0u64;
    let mut measured_at = 0;
    while streams.iter().any(|s| !s.done)
        && !CANCEL.load(Ordering::Acquire)
        && util::now_ms().wrapping_sub(start) < 30000
    {
        let mut progress = false;
        for s in &mut streams {
            if s.done {
                continue;
            }
            let available = anyos_std::net::tcp_recv_available(s.fd);
            if available >= u32::MAX - 1 {
                s.valid = s.valid
                    && s.body
                    && s.expected.map(|n| s.bytes == n.min(LIMIT)).unwrap_or(false);
                s.done = true;
                continue;
            }
            if available == 0 {
                continue;
            }
            let mut buf = [0u8; 16384];
            let n = anyos_std::net::tcp_recv(s.fd, &mut buf) as usize;
            if n == 0 || n > buf.len() {
                s.done = true;
                continue;
            }
            progress = true;
            let payload = if s.body {
                n
            } else {
                s.header.extend_from_slice(&buf[..n]);
                if let Some(i) = s.header.windows(4).position(|w| w == b"\r\n\r\n") {
                    s.expected = rules::download_length(&s.header[..i]);
                    s.valid = s.expected.is_some();
                    s.body = true;
                    s.header.len() - i - 4
                } else {
                    if s.header.len() > 32768 {
                        s.valid = false;
                        s.done = true;
                    }
                    0
                }
            };
            let old = s.bytes;
            s.bytes += payload as u64;
            if s.expected.map(|n| s.bytes > n).unwrap_or(false) {
                s.valid = false;
            }
            let warm = 65536u64;
            if s.bytes > warm {
                if measured_at == 0 {
                    measured_at = util::now_ms();
                }
                total += s.bytes.saturating_sub(warm) - old.saturating_sub(warm);
            }
            if s.bytes >= LIMIT || s.expected == Some(s.bytes) || !s.valid {
                s.done = true;
            }
        }

        if !progress {
            util::sleep(1);
        }
    }
    let ok = streams.len() == 4
        && streams.iter().all(|s| {
            s.done
                && s.valid
                && s.body
                && s.bytes > 65536
                && s.expected.map(|n| s.bytes >= n.min(LIMIT)).unwrap_or(false)
        })
        && !CANCEL.load(Ordering::Acquire);
    for s in streams {
        anyos_std::net::tcp_close(s.fd);
    }
    let elapsed = if measured_at == 0 {
        0
    } else {
        util::now_ms().wrapping_sub(measured_at).max(1)
    };
    (ok, total, elapsed)
}

fn parallel_upload(ip: core::net::IpAddr, port: u16, authority: &str, path: &str) -> bool {
    struct Stream {
        fd: u32,
        sent: u64,
        response: anyos_std::Vec<u8>,
        done: bool,
        valid: bool,
    }
    let mut streams = anyos_std::Vec::new();
    let request=format!("POST /{} HTTP/1.0\r\nHost: {}\r\nContent-Type: application/octet-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",path,authority,LIMIT);
    for _ in 0..4 {
        if CANCEL.load(Ordering::Acquire) {
            break;
        }
        let fd = util::connect_ip(ip, port, 2000);
        if fd == u32::MAX {
            continue;
        }
        let mut sent = 0;
        let send_start = util::now_ms();
        while sent < request.len()
            && util::now_ms().wrapping_sub(send_start) < 2000
            && !CANCEL.load(Ordering::Acquire)
        {
            let n = anyos_std::net::tcp_send(fd, &request.as_bytes()[sent..]) as usize;
            if n > request.len() - sent {
                break;
            }
            if n == 0 {
                util::sleep(2);
                continue;
            }
            sent += n;
        }
        if sent != request.len() {
            anyos_std::net::tcp_close(fd);
            continue;
        }
        streams.push(Stream {
            fd,
            sent: 0,
            response: anyos_std::Vec::new(),
            done: false,
            valid: false,
        });
    }
    let start = util::now_ms();
    let mut measured_at = 0;
    let mut total = 0u64;
    let buf = [0xA7u8; 16384];
    while streams.iter().any(|s| !s.done)
        && util::now_ms().wrapping_sub(start) < 30000
        && !CANCEL.load(Ordering::Acquire)
    {
        let mut progress = false;
        for s in &mut streams {
            if s.done {
                continue;
            }
            if s.sent < LIMIT {
                let count = (LIMIT - s.sent).min(buf.len() as u64) as usize;
                let n = anyos_std::net::tcp_send(s.fd, &buf[..count]) as usize;
                if n > count {
                    s.done = true;
                    continue;
                }
                progress |= n > 0;
                let old = s.sent;
                s.sent += n as u64;
                if s.sent > 65536 {
                    if measured_at == 0 {
                        measured_at = util::now_ms();
                    }
                    total += s.sent.saturating_sub(65536) - old.saturating_sub(65536);
                }
            }
            let avail = anyos_std::net::tcp_recv_available(s.fd);
            if avail >= u32::MAX - 1 {
                s.done = true;
                continue;
            }
            if avail > 0 {
                let mut buf = [0u8; 1024];
                let n = anyos_std::net::tcp_recv(s.fd, &mut buf) as usize;
                if n == 0 || n > buf.len() {
                    s.done = true;
                    continue;
                }
                progress = true;
                s.response.extend_from_slice(&buf[..n]);
                if s.response.windows(4).any(|w| w == b"\r\n\r\n") {
                    s.valid = s.sent == LIMIT
                        && (s.response.starts_with(b"HTTP/1.0 2")
                            || s.response.starts_with(b"HTTP/1.1 2"));
                    s.done = true;
                }
                if s.response.len() > 32768 {
                    s.done = true;
                }
            }
        }

        if !progress {
            util::sleep(1);
        }
    }
    let valid =
        streams.len() == 4 && streams.iter().all(|s| s.valid) && !CANCEL.load(Ordering::Acquire);
    for s in streams {
        anyos_std::net::tcp_close(s.fd);
    }
    let mut state = STATE.lock();
    state.bytes = total;
    state.write_ms = if measured_at == 0 {
        0
    } else {
        util::now_ms().wrapping_sub(measured_at).max(1)
    };
    state.write_ok = valid;
    valid
}

/// Headless native acceptance. Only explicit loopback/QEMU fixture endpoints.
pub fn acceptance(endpoint: &str) {
    crate::store::init();
    let mut pool = Pool::new();
    let subnet_ok = crate::subnet::calculate("192.168.7.129/25")
        .map(|s| {
            format!("{}", s.network) == "192.168.7.128" && format!("{}", s.last) == "192.168.7.255"
        })
        .unwrap_or(false)
        && crate::subnet::calculate("2001:db8::1234/64")
            .map(|s| format!("{}", s.network) == "2001:db8::")
            .unwrap_or(false);
    if !subnet_ok {
        anyos_std::println!("SONAR_SUBNET_FAIL");
        return;
    }
    anyos_std::println!("SONAR_SUBNET_OK");
    if crate::security_rules::findings(23, false, "").len() != 1
        || !crate::security_rules::findings(445, false, "SMB").is_empty()
    {
        anyos_std::println!("SONAR_SECURITY_FAIL");
        return;
    }
    anyos_std::println!("SONAR_SECURITY_OK");
    let _ = anyos_std::fs::mkdir("/tmp");
    if let Err(e) = start(&mut pool, "/tmp") {
        anyos_std::println!("SONAR_FS_FAIL {}", e);
        return;
    }
    if !accept_wait(&mut pool, 70000) {
        return;
    }
    {
        let s = STATE.lock();
        if !s.write_ok || !s.read_ok {
            anyos_std::println!("SONAR_FS_FAIL {}", s.message);
            return;
        }
    }
    anyos_std::println!("SONAR_FS_OK");
    let url = endpoint.trim();
    if let Err(e) = http_start(&mut pool, url) {
        anyos_std::println!("SONAR_HTTP_FAIL {}", e);
        return;
    }
    if !accept_wait(&mut pool, 80000) {
        return;
    }
    {
        let s = STATE.lock();
        if !s.write_ok || !s.read_ok {
            anyos_std::println!(
                "SONAR_HTTP_FAIL {} bytes={} read={}",
                s.message,
                s.bytes,
                s.read_bytes
            );
            return;
        }
    }
    anyos_std::println!("SONAR_HTTP_OK");
    {
        let s = STATE.lock();
        anyos_std::println!(
            "SONAR_ICMP sent={} lost={} baseline_us={} loaded_us={}",
            s.ping_sent,
            s.ping_lost,
            s.ping_baseline_us,
            s.ping_loaded_us
        );
        if s.ping_sent == 0 {
            anyos_std::println!("SONAR_ICMP_FAIL no sampler");
            return;
        }
    }
    let authority = url
        .strip_prefix("http://")
        .unwrap_or("")
        .split('/')
        .next()
        .unwrap_or("");
    let Some((host, port)) = authority.rsplit_once(':') else {
        anyos_std::println!("SONAR_PEER_FAIL endpoint");
        return;
    };
    let port = port.parse::<u16>().unwrap_or(0).saturating_add(1);
    if let Err(e) = peer_start(&mut pool, host, port, false) {
        anyos_std::println!("SONAR_PEER_FAIL {}", e);
        return;
    }
    if !accept_wait(&mut pool, 80000) {
        return;
    }
    {
        let s = STATE.lock();
        if !s.write_ok || !s.read_ok {
            anyos_std::println!("SONAR_PEER_FAIL {}", s.message);
            return;
        }
    }
    anyos_std::println!("SONAR_PEER_OK");
    crate::store::flush();
    anyos_std::println!("SONAR_SPEED_ACCEPTANCE_OK");
}
fn accept_wait(pool: &mut Pool, timeout: u32) -> bool {
    let begin = util::now_ms();
    while pool.reap() {
        if util::now_ms().wrapping_sub(begin) > timeout {
            cancel();
            anyos_std::println!("SONAR_SPEED_TIMEOUT");
            return false;
        }
        util::sleep(10);
    }
    true
}

static PING_STOP: AtomicBool = AtomicBool::new(false);
static PING_TARGET: Lock<core::net::IpAddr> =
    Lock::new(core::net::IpAddr::V4(core::net::Ipv4Addr::UNSPECIFIED));
fn ping_start(ip: core::net::IpAddr) -> Option<anyos_std::process::Thread> {
    let mut total = 0u64;
    let mut received = 0;
    for seq in 0..3 {
        if CANCEL.load(Ordering::Acquire) {
            break;
        }
        let rtt = util::ping_ip(ip, 0x7300 + seq, 500);
        if rtt != u32::MAX {
            total += rtt as u64;
            received += 1;
        }
    }
    STATE.lock().ping_baseline_us = if received == 0 {
        u32::MAX
    } else {
        (total / received) as u32
    };
    *PING_TARGET.lock() = ip;
    PING_STOP.store(false, Ordering::Release);
    anyos_std::process::Thread::spawn_with_stack(ping_worker, 64 * 1024, "sonar-speed-ping").ok()
}
fn ping_worker() {
    let ip = *PING_TARGET.lock();
    let mut seq = 0x7400u16;
    let begin = util::now_ms();
    while !PING_STOP.load(Ordering::Acquire)
        && !CANCEL.load(Ordering::Acquire)
        && util::now_ms().wrapping_sub(begin) < 70000
    {
        let rtt = util::ping_ip(ip, seq, 500);
        seq = seq.wrapping_add(1);
        let mut s = STATE.lock();
        s.ping_sent = s.ping_sent.saturating_add(1);
        if rtt == u32::MAX {
            s.ping_lost = s.ping_lost.saturating_add(1);
        } else {
            s.ping_loaded_us = if s.ping_loaded_us == u32::MAX {
                rtt
            } else {
                s.ping_loaded_us.max(rtt)
            };
        }
        drop(s);
        for _ in 0..10 {
            if PING_STOP.load(Ordering::Acquire) || CANCEL.load(Ordering::Acquire) {
                break;
            }
            util::sleep(20);
        }
    }
}
fn ping_stop(thread: Option<anyos_std::process::Thread>) {
    PING_STOP.store(true, Ordering::Release);
    if let Some(thread) = thread {
        thread.join();
    }
}
