//! Loads the files that a check of certificates needs and keeps them for
//! everybody: lists of revoked certificates and certificates that a server
//! left out. Programs ask through `libtls` and check the signatures
//! themselves, so nothing here is trusted. See docs/certificates.md.
#![no_std]
#![no_main]
use alloc::{format, string::String, vec::Vec};
use anyos_std::process::Thread;

mod cache;
mod http;

use cache::Kind;
use anyos_std::lock::Lock;

anyos_std::entry!(main);

/// Downloads at the same time, and those that wait for one of them.
const RUNNING: usize = 4;
const WAITING: usize = 32;
/// After a failure nobody asks the server again for this long.
const PAUSE_MS: u32 = 60_000;
const NETWORK: u32 = 1 << 1;

struct Job {
    url: String,
    kind: Kind,
    /// Pipes of the programs that wait for the file.
    replies: Vec<String>,
    thread: Option<Thread>,
}

/// Addresses for new threads, and what the threads loaded.
static NEXT: Lock<Vec<(String, Kind)>> = Lock::new(Vec::new());
static DONE: Lock<Vec<(String, bool)>> = Lock::new(Vec::new());

fn main() {
    let mut lifecycle = libsvc::ServiceLifecycle::connect("certd").ok();
    if let Some(l) = lifecycle.as_mut() {
        let _ = l.notify_starting();
    }
    cache::prepare();
    let pipe = anyos_std::ipc::pipe_create("certd");
    if pipe == 0 || pipe == u32::MAX {
        anyos_std::println!("certd: cannot create pipe");
        return;
    }
    anyos_std::println!("certd: ready");
    if let Some(l) = lifecycle.as_mut() {
        let _ = l.notify_ready();
        let _ = l.set_health("ready");
    }
    let mut jobs: Vec<Job> = Vec::new();
    let mut failed: Vec<(String, u32)> = Vec::new();
    let mut pending: Vec<u8> = Vec::new();
    loop {
        let mut buf = [0u8; 2048];
        let n = anyos_std::ipc::pipe_read(pipe, &mut buf);
        if n == u32::MAX {
            return;
        }
        pending.extend_from_slice(&buf[..n as usize]);
        while let Some(end) = pending.iter().position(|&b| b == b'\n') {
            let line: Vec<u8> = pending.drain(..=end).collect();
            if let Ok(line) = core::str::from_utf8(&line[..end]) {
                request(line, &mut jobs, &failed);
            }
        }
        if pending.len() > 4096 {
            pending.clear();
        }
        finish(&mut jobs, &mut failed);
        start(&mut jobs);
        if n == 0 {
            if !jobs.is_empty() {
                anyos_std::process::sleep(5);
            } else if anyos_std::ipc::pipe_wait_readable(pipe) != 1 {
                return;
            }
        }
    }
}

/// `number of the sender, pipe for the answer, LIST or CERT, address`
fn request(line: &str, jobs: &mut Vec<Job>, failed: &[(String, u32)]) {
    let mut fields = line.split('\t');
    let (Some(tid), Some(reply), Some(verb), Some(url), None) =
        (fields.next(), fields.next(), fields.next(), fields.next(), fields.next())
    else {
        return;
    };
    let good = reply.len() <= 63 && reply.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
    let Some(tid) = tid.parse().ok().filter(|tid| good && reply.starts_with(&format!("certd-{tid}-"))) else { return };
    let kind = match verb {
        "LIST" => Kind::List,
        "CERT" => Kind::Certificate,
        _ => return answer(reply, None),
    };
    // An address can carry a message, so the sender needs the network itself.
    if !may_use_network(tid) || url.len() > 500 || !url.bytes().all(|b| b.is_ascii_graphic()) {
        return answer(reply, None);
    }
    if cache::is_fresh(url, kind) {
        return answer(reply, Some(url));
    }
    if let Some(job) = jobs.iter_mut().find(|job| job.url == url) {
        if job.replies.len() < WAITING {
            job.replies.push(reply.into());
        }
        return;
    }
    let paused = failed.iter().any(|(known, at)| known == url && anyos_std::sys::uptime_ms().wrapping_sub(*at) < PAUSE_MS);
    if paused || jobs.len() >= WAITING {
        return answer(reply, cache::exists(url).then_some(url));
    }
    jobs.push(Job { url: url.into(), kind, replies: [reply.into()].into(), thread: None });
}

fn start(jobs: &mut [Job]) {
    let running = jobs.iter().filter(|job| job.thread.is_some()).count();
    for job in jobs.iter_mut().filter(|job| job.thread.is_none()).take(RUNNING.saturating_sub(running)) {
        NEXT.with(|next| next.push((job.url.clone(), job.kind)));
        match Thread::spawn_with_stack(load, 128 * 1024, "certd-load") {
            Ok(thread) => job.thread = Some(thread),
            Err(_) => {
                NEXT.with(|next| next.retain(|(url, _)| *url != job.url));
                return;
            }
        }
    }
}

fn load() {
    if let Some((url, kind)) = NEXT.with(|next| next.pop()) {
        let good = http::get(&url, kind.limit()).is_some_and(|file| cache::store(&url, &file));
        DONE.with(|done| done.push((url, good)));
    }
}

fn finish(jobs: &mut Vec<Job>, failed: &mut Vec<(String, u32)>) {
    for (url, good) in DONE.with(core::mem::take) {
        let Some(at) = jobs.iter().position(|job| job.url == url) else { continue };
        // Any thread can have taken this address. Each of them ends by itself.
        let mut job = jobs.swap_remove(at);
        // An old list is better than none.
        let there = good || cache::exists(&url);
        for reply in &job.replies {
            answer(reply, there.then_some(&url));
        }
        failed.retain(|(known, _)| *known != url);
        if !good {
            anyos_std::println!("certd: cannot load {}", url);
            if failed.len() >= 64 {
                failed.remove(0);
            }
            failed.push((url, anyos_std::sys::uptime_ms()));
        }
        if let Some(thread) = job.thread.take() {
            thread.join();
        }
    }
}

fn answer(reply: &str, url: Option<&str>) {
    let pipe = anyos_std::ipc::pipe_open(reply);
    if pipe != 0 && pipe != u32::MAX {
        let text = url.map_or(String::from("ERR\n"), |url| format!("OK\t{}\n", cache::name(url)));
        let _ = anyos_std::ipc::pipe_write(pipe, text.as_bytes());
    }
}

fn may_use_network(tid: u32) -> bool {
    let mut id = [0u8; 72];
    id[..4].copy_from_slice(&tid.to_le_bytes());
    anyos_std::sys::sysinfo(9, &mut id) != u32::MAX && id[68] & NETWORK as u8 != 0
}
