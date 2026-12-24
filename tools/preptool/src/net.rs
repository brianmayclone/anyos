//! Downloads over HTTPS with progress, resume and cancellation
use sha2::{Digest, Sha256};
use std::{
    fs, io,
    io::{Read, Write},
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
/// Load a file, continuing one that is there. The checksum is up to the caller.
pub fn file(url: &str, to: &Path, size: u64, stop: &Stop, progress: &mut dyn FnMut(u64, u64)) -> Result<()> {
    let mut have = fs::metadata(to).map_or(0, |m| m.len());
    if have > size {
        have = 0;
    }
    let mut misses = 0;
    while have < size {
        let answer = call(url, None, have, stop)?;
        let resumed = answer.status() == 206;
        if !resumed {
            have = 0;
        }
        let mut out = fs::OpenOptions::new().create(true).write(true).truncate(!resumed).append(false).open(to).map_err(Error::Disk)?;
        io::Seek::seek(&mut out, io::SeekFrom::Start(have)).map_err(Error::Disk)?;
        let start = have;
        let mut from = answer.into_reader();
        let mut part = vec![0; 256 << 10];
        loop {
            stop.check()?;
            // A lost connection continues from here.
            let Ok(n @ 1..) = from.read(&mut part) else { break };
            out.write_all(&part[..n]).map_err(Error::Disk)?;
            have += n as u64;
            if have > size {
                return Err(Error::Damaged);
            }
            progress(have, size);
        }
        misses = if have > start { 0 } else { misses + 1 };
        if misses == 3 {
            return Err(failed("interrupted"));
        }
    }
    Ok(())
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
