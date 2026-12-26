//! Downloads over HTTPS with progress, resume and cancellation
use sha2::{Digest, Sha256};
use std::{
    fs, io,
    io::{Read, Seek, SeekFrom, Write},
    path::Path,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, OnceLock,
    },
    time::Duration,
};

#[derive(Debug)]
pub enum Error {
    /// No connection, or the server refuses
    Network(String),
    /// The content differs from its published checksum.
    Damaged,
    Disk(io::Error),
    Stopped,
}
pub type Result<T> = std::result::Result<T, Error>;
/// Set by the user interface to cancel
#[derive(Clone, Default)]
pub struct Stop(Arc<AtomicBool>);
impl Stop {
    pub fn set(&self) {
        self.0.store(true, Ordering::Relaxed);
    }
    pub fn check(&self) -> Result<()> {
        if self.0.load(Ordering::Relaxed) { Err(Error::Stopped) } else { Ok(()) }
    }
}

impl libprep::Net for Stop {
    type Error = Error;
    fn text(&self, url: &str, form: Option<&str>) -> Result<String> {
        text(url, form, self)
    }
    fn bytes(&self, url: &str, limit: usize, progress: &mut dyn FnMut(u64, u64)) -> Result<Vec<u8>> {
        bytes(url, limit, self, progress)
    }
    fn look(&self, url: &str) -> Result<(String, u64, String)> {
        look(url, self)
    }
    fn wait(&self, seconds: u64) -> Result<()> {
        for _ in 0..seconds * 5 {
            self.check()?;
            std::thread::sleep(Duration::from_millis(200));
        }
        Ok(())
    }
    fn odd(what: &str) -> Error {
        Error::Network(what.into())
    }
    fn damaged() -> Error {
        Error::Damaged
    }
}
/// An image that gets more files
pub struct Image<'a>(pub &'a mut fs::File);
impl libprep::iso::Disk for Image<'_> {
    type Error = io::Error;
    fn size(&mut self) -> io::Result<u64> {
        self.0.seek(SeekFrom::End(0))
    }
    fn read_at(&mut self, at: u64, b: &mut [u8]) -> io::Result<()> {
        self.0.seek(SeekFrom::Start(at))?;
        self.0.read_exact(b)
    }
    fn write_at(&mut self, at: u64, b: &[u8]) -> io::Result<()> {
        self.0.seek(SeekFrom::Start(at))?;
        self.0.write_all(b)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.0.flush()
    }
    fn bad(why: &'static str) -> io::Error {
        io::Error::new(io::ErrorKind::InvalidData, why)
    }
}

fn agent() -> &'static ureq::Agent {
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    AGENT.get_or_init(|| {
        ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_secs(20))
            .timeout_read(Duration::from_secs(45))
            .user_agent("anyOS-Install-Preparation")
            .try_proxy_from_env(true)
            .build()
    })
}
fn failed(e: impl ToString) -> Error {
    Error::Network(e.to_string())
}
/// A second attempt helps against short interruptions.
fn call(url: &str, form: Option<&str>, from: u64, stop: &Stop) -> Result<ureq::Response> {
    let mut last = None;
    for pause in [0, 1, 4] {
        stop.check()?;
        std::thread::sleep(Duration::from_secs(pause));
        let answer = match form {
            Some(f) => agent().post(url).set("Content-Type", "application/x-www-form-urlencoded").send_string(f),
            None if from > 0 => agent().get(url).set("Range", &format!("bytes={from}-")).call(),
            None => agent().get(url).call(),
        };
        match answer {
            Ok(r) => return Ok(r),
            Err(ureq::Error::Status(code, _)) if code < 500 => return Err(failed(format!("HTTP {code}"))),
            Err(e) => last = Some(failed(e)),
        }
    }
    Err(last.unwrap())
}
pub fn text(url: &str, form: Option<&str>, stop: &Stop) -> Result<String> {
    let mut out = String::new();
    call(url, form, 0, stop)?.into_reader().take(16 << 20).read_to_string(&mut out).map_err(failed)?;
    Ok(out)
}
/// Where an address leads, with the size and the date of the file there
pub fn look(url: &str, stop: &Stop) -> Result<(String, u64, String)> {
    stop.check()?;
    let r = agent().head(url).call().map_err(failed)?;
    Ok((r.get_url().into(), length(&r), r.header("Last-Modified").unwrap_or("").into()))
}
fn length(r: &ureq::Response) -> u64 {
    r.header("Content-Length").and_then(|n| n.parse().ok()).unwrap_or(0)
}
pub fn bytes(url: &str, limit: usize, stop: &Stop, progress: &mut dyn FnMut(u64, u64)) -> Result<Vec<u8>> {
    let answer = call(url, None, 0, stop)?;
    let total = length(&answer);
    let mut from = answer.into_reader();
    let mut out = Vec::new();
    let mut part = vec![0; 128 << 10];
    loop {
        stop.check()?;
        let n = from.read(&mut part).map_err(failed)?;
        if n == 0 {
            break;
        }
        out.extend_from_slice(&part[..n]);
        if out.len() > limit {
            return Err(Error::Damaged);
        }
        progress(out.len() as u64, total);
    }
    if total != 0 && out.len() as u64 != total {
        return Err(failed("incomplete"));
    }
    Ok(out)
}
/// Pauses before a lost connection is tried again, in seconds
const PAUSES: [u64; 4] = [1, 3, 6, 10];
/// Load a file, continuing one that is there. The checksum is up to the caller.
pub fn file(url: &str, to: &Path, size: u64, stop: &Stop, progress: &mut dyn FnMut(u64, u64)) -> Result<()> {
    let mut have = fs::metadata(to).map_or(0, |m| m.len());
    if have > size {
        have = 0;
    }
    let (mut misses, mut any) = (0, false);
    while have < size {
        let start = have;
        match part(url, to, &mut have, size, stop, progress) {
            Ok(()) => {}
            // The server has no such place: from the beginning.
            Err(Error::Network(e)) if e == "HTTP 416" && have > 0 => have = 0,
            // An interruption passes. Without any connection waiting is no use.
            Err(Error::Network(e)) if any && !e.starts_with("HTTP ") => {}
            Err(e) => return Err(e),
        }
        any |= have > start;
        misses = if have > start { 0 } else { misses + 1 };
        if have < size {
            let Some(pause) = PAUSES.get(misses) else { return Err(failed("interrupted")) };
            for _ in 0..pause * 5 {
                stop.check()?;
                std::thread::sleep(Duration::from_millis(200));
            }
        }
    }
    Ok(())
}
/// Load from `have` until the end or an interruption.
fn part(url: &str, to: &Path, have: &mut u64, size: u64, stop: &Stop, progress: &mut dyn FnMut(u64, u64)) -> Result<()> {
    let answer = call(url, None, *have, stop)?;
    let resumed = answer.status() == 206;
    if resumed && !answer.header("Content-Range").is_some_and(|r| r.starts_with(&format!("bytes {have}-"))) {
        *have = 0;
        return Err(failed("range"));
    }
    if !resumed {
        *have = 0;
    }
    let mut out = fs::OpenOptions::new().create(true).write(true).truncate(!resumed).open(to).map_err(Error::Disk)?;
    io::Seek::seek(&mut out, io::SeekFrom::Start(*have)).map_err(Error::Disk)?;
    let mut from = answer.into_reader();
    let mut b = vec![0; 256 << 10];
    loop {
        stop.check()?;
        let Ok(n @ 1..) = from.read(&mut b) else { return Ok(()) };
        if *have + n as u64 > size {
            return Err(Error::Damaged);
        }
        out.write_all(&b[..n]).map_err(Error::Disk)?;
        *have += n as u64;
        progress(*have, size);
    }
}
/// SHA-256 of a file
pub fn digest(path: &Path, stop: &Stop, progress: &mut dyn FnMut(u64, u64)) -> Result<[u8; 32]> {
    let mut from = fs::File::open(path).map_err(Error::Disk)?;
    let total = from.metadata().map_err(Error::Disk)?.len();
    let (mut hash, mut part, mut done) = (Sha256::new(), vec![0; 1 << 20], 0);
    loop {
        stop.check()?;
        let n = from.read(&mut part).map_err(Error::Disk)?;
        if n == 0 {
            return Ok(hash.finalize().into());
        }
        hash.update(&part[..n]);
        done += n as u64;
        progress(done, total);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{io::BufRead, net::TcpListener};
    const SIZE: usize = 900_000;
    fn content() -> Vec<u8> {
        (0..SIZE).map(|i| (i * 7 >> 4) as u8).collect()
    }
    /// A server that breaks off after `cut` bytes and notes where it was asked
    /// to begin
    fn server(ranges: bool, cut: usize) -> (String, Arc<std::sync::Mutex<Vec<usize>>>) {
        let door = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/a.iso", door.local_addr().unwrap());
        let asked = Arc::new(std::sync::Mutex::new(Vec::new()));
        let note = asked.clone();
        std::thread::spawn(move || {
            for mut line in door.incoming().flatten() {
                let mut from = 0;
                for l in io::BufReader::new(line.try_clone().unwrap()).lines().map_while(|l| l.ok()).take_while(|l| !l.is_empty()) {
                    if let Some(n) = l.to_ascii_lowercase().strip_prefix("range: bytes=") {
                        from = n.trim_end_matches('-').parse().unwrap();
                    }
                }
                note.lock().unwrap().push(from);
                let start = if ranges { from } else { 0 };
                let head = if start > 0 { format!("206 Partial Content\r\nContent-Range: bytes {start}-{}/{SIZE}", SIZE - 1) } else { "200 OK".into() };
                let _ = write!(line, "HTTP/1.1 {head}\r\nConnection: close\r\nContent-Length: {}\r\n\r\n", SIZE - start);
                let _ = line.write_all(&content()[start..SIZE.min(start + cut)]);
            }
        });
        (url, asked)
    }
    fn place(name: &str) -> std::path::PathBuf {
        let p = std::env::temp_dir().join(format!("anyos-prep-{}-{name}", std::process::id()));
        let _ = fs::remove_file(&p);
        p
    }
    #[test]
    fn continues_after_an_interruption() {
        let ((url, asked), to) = (server(true, 400_000), place("resume"));
        file(&url, &to, SIZE as u64, &Stop::default(), &mut |_, _| {}).unwrap();
        assert!(fs::read(&to).unwrap() == content());
        assert_eq!(*asked.lock().unwrap(), [0, 400_000, 800_000]);
        fs::remove_file(to).unwrap();
    }
    #[test]
    fn continues_after_a_cancellation() {
        let ((url, asked), to) = (server(true, SIZE), place("cancel"));
        let stop = Stop::default();
        let end = file(&url, &to, SIZE as u64, &stop, &mut |_, _| stop.set());
        assert!(matches!(end, Err(Error::Stopped)));
        let have = fs::metadata(&to).unwrap().len() as usize;
        assert!(have > 0 && have < SIZE);
        file(&url, &to, SIZE as u64, &Stop::default(), &mut |_, _| {}).unwrap();
        assert!(fs::read(&to).unwrap() == content());
        assert_eq!(*asked.lock().unwrap(), [0, have]);
        fs::remove_file(to).unwrap();
    }
    #[test]
    fn starts_over_where_a_server_cannot_continue() {
        let ((url, _), to) = (server(false, SIZE), place("whole"));
        fs::write(&to, [9; 5000]).unwrap();
        file(&url, &to, SIZE as u64, &Stop::default(), &mut |_, _| {}).unwrap();
        assert!(fs::read(&to).unwrap() == content());
        fs::remove_file(to).unwrap();
    }
}
