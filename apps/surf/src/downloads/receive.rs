//! The thread that writes one file.
use super::{Phase, Shared};
use crate::http::{self, download, CookieJar, Files, Transfer, Url};
use crate::mailbox::Mailbox;
use alloc::{string::String, sync::Arc, vec, vec::Vec};
use anyos_std::fs;
use core::sync::atomic::Ordering::Relaxed;

const STACK: usize = 1024 * 1024;
/// The decoder needs the compressed input in memory.
const MAX_CODED: usize = 256 << 20;
/// Bound disk use for expanding gzip transfers independently of web pages.
const MAX_GZIP_FILE: usize = 512 << 20;

pub(super) enum Source {
    Open(Transfer, String),
    Fetch(Url, CookieJar),
    Data(Vec<u8>),
}

pub(super) struct Job {
    pub source: Source,
    pub part: String,
    pub shared: Arc<Shared>,
}

static JOBS: Mailbox<Job> = Mailbox::new();

/// UI thread only: threads end together with the one that started them.
pub(super) fn submit(job: Job) -> bool {
    let shared = job.shared.clone();
    JOBS.with_queue(|jobs| jobs.push_back(job));
    match anyos_std::process::Thread::spawn_with_stack(run, STACK, "surf-download") {
        Ok(thread) => crate::track_worker(thread, STACK),
        Err(_) => {
            JOBS.with_queue(|jobs| jobs.retain(|job| !Arc::ptr_eq(&job.shared, &shared)));
            return false;
        }
    }
    true
}

fn run() {
    // Ending the thread does not drop what it still holds.
    if let Some(job) = JOBS.with_queue(|jobs| jobs.pop_front()) {
        let shared = job.shared.clone();
        let part = job.part.clone();
        let result = receive(job).and_then(|()| {
            shared.complete.store(true, Relaxed);
            place(&shared, &part)
        });
        if result.is_err() {
            fs::unlink(&part);
        }
        shared.end(match result {
            Ok(()) => Phase::Done,
            Err(phase) => phase,
        });
    }
    anyos_std::process::exit(0);
}

struct Part(u32);

impl Part {
    fn create(path: &str) -> Result<Self, Phase> {
        let fd = fs::open(path, fs::O_WRITE | fs::O_CREATE | fs::O_TRUNC);
        if fd == u32::MAX { Err(Phase::NoSpace) } else { Ok(Self(fd)) }
    }

    fn write(&self, mut bytes: &[u8]) -> bool {
        while !bytes.is_empty() {
            let n = fs::write(self.0, bytes);
            if n == 0 || n as usize > bytes.len() {
                return false;
            }
            bytes = &bytes[n as usize..];
        }
        true
    }
}

impl Drop for Part {
    fn drop(&mut self) {
        fs::close(self.0);
    }
}

fn receive(job: Job) -> Result<(), Phase> {
    let shared = &*job.shared;
    let part = Part::create(&job.part)?;
    let (mut transfer, headers) = match job.source {
        Source::Open(transfer, headers) => (transfer, headers),
        Source::Data(data) => {
            shared.total.store(data.len() as u64, Relaxed);
            if !part.write(&data) {
                return Err(Phase::NoSpace);
            }
            shared.received.store(data.len() as u64, Relaxed);
            return Ok(());
        }
        Source::Fetch(url, mut cookies) => {
            let mut pool = http::ConnPool::new();
            pool.files = Files::HandOverAll;
            let response = http::fetch(&url, &mut cookies, &mut pool).map_err(|_| Phase::Failed)?;
            (response.transfer.ok_or(Phase::Failed)?, response.headers)
        }
    };
    shared.kind.push(download::media_type(&headers));
    let mut body = download::Body::new(&headers).ok_or(Phase::Failed)?;
    shared.total.store(body.total.unwrap_or(0), Relaxed);
    let coded = download::coded(&headers);
    let mut packed = Vec::new();
    let mut full = false;
    let mut take = |bytes: &[u8]| {
        shared.received.fetch_add(bytes.len() as u64, Relaxed);
        if coded {
            if bytes.len() > MAX_CODED - packed.len() {
                return false;
            }
            packed.extend_from_slice(bytes);
            return true;
        }
        full = !part.write(bytes);
        !full
    };
    let first = core::mem::take(&mut transfer.first);
    let mut fed = body.feed(&first, &mut take);
    let mut buf = vec![0u8; 64 * 1024];
    while fed.is_some() && !body.done() && !shared.cancelled() {
        let n = transfer.read(&mut buf);
        if n == 0 {
            break;
        }
        fed = body.feed(&buf[..n], &mut take);
    }
    if full {
        return Err(Phase::NoSpace);
    }
    if fed.is_none() || shared.cancelled() || !body.complete() {
        return Err(Phase::Failed);
    }
    if coded {
        let size = if libzip::gzip::is_gzip(&packed)
            && http::find_header_value(&headers, "content-encoding")
                .is_some_and(|encoding| encoding.eq_ignore_ascii_case("gzip"))
        {
            write_gzip(&part, shared, &packed)?
        } else {
            let bytes = http::unpack(packed, &headers).ok_or(Phase::Failed)?;
            if !part.write(&bytes) {
                return Err(Phase::NoSpace);
            }
            bytes.len()
        };
        // Progress uses bytes on the wire. The finished row shows the saved size.
        shared.total.store(size as u64, Relaxed);
        shared.received.store(size as u64, Relaxed);
    }
    Ok(())
}

/// Keep output in the private part file until the final read validates CRC and size.
fn write_gzip(part: &Part, shared: &Shared, packed: &[u8]) -> Result<usize, Phase> {
    let mut reader = libzip::gzip::GzipReader::new(packed).ok_or(Phase::Failed)?;
    let mut remaining = MAX_GZIP_FILE;
    while !shared.cancelled() {
        let chunk = reader.take(64 * 1024).ok_or(Phase::Failed)?;
        if chunk.is_empty() {
            return Ok(MAX_GZIP_FILE - remaining);
        }
        remaining = remaining.checked_sub(chunk.len()).ok_or(Phase::Failed)?;
        if !part.write(chunk) {
            return Err(Phase::NoSpace);
        }
    }
    Err(Phase::Failed)
}

/// Wait for the user's choice and move the complete file there.
fn place(shared: &Shared, part: &str) -> Result<(), Phase> {
    let target = loop {
        if shared.cancelled() {
            return Err(Phase::Failed);
        }
        if let Some(path) = shared.target.with_queue(|paths| paths.pop_front()) {
            break path;
        }
        anyos_std::process::sleep(50);
    };
    // The dialog has already asked before replacing a file.
    let mut stat = [0u32; 7];
    if fs::stat(&target, &mut stat) == 0 && fs::unlink(&target) != 0 {
        return Err(Phase::NoSpace);
    }
    if fs::rename(part, &target) == 0 {
        return Ok(());
    }
    // Another volume.
    let from = fs::open(part, 0);
    if from == u32::MAX {
        return Err(Phase::Failed);
    }
    let copied = Part::create(&target).and_then(|to| {
        let mut buf = vec![0u8; 256 * 1024];
        loop {
            let n = fs::read(from, &mut buf);
            if n == 0 {
                return Ok(());
            }
            if n as usize > buf.len() || shared.cancelled() {
                return Err(Phase::Failed);
            }
            if !to.write(&buf[..n as usize]) {
                return Err(Phase::NoSpace);
            }
        }
    });
    fs::close(from);
    fs::unlink(if copied.is_ok() { part } else { &target });
    copied
}
