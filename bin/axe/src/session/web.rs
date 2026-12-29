//! Opt-in guest experiment. Named pipes do not provide app isolation.
//! Only synthetic data and a dedicated VM host test server are supported.
use crate::apps::Record;
use anyos_std::{format, ipc, permissions, println, process, sys, Box, String, Vec};
use core::sync::atomic::{AtomicBool, AtomicPtr, Ordering};
use libwebwire::{
    broker::{Request, Response},
    Frames, HEADER,
};

mod http;

const PROGRAM: &str = "/System/bin/webview";
const NETWORK: u32 = 1 << 1;

fn name() -> Option<String> {
    let mut nonce = [0; 16];
    sys::random_strong(&mut nonce).then(|| format!("axe-web-{:032x}", u128::from_le_bytes(nonce)))
}

struct Pipe(u32);

impl Pipe {
    fn new() -> Option<Self> {
        let id = ipc::pipe_create(&name()?);
        (!matches!(id, 0 | u32::MAX)).then(|| Self(id))
    }
}

impl Drop for Pipe {
    fn drop(&mut self) {
        ipc::pipe_close(self.0);
    }
}

struct Broker {
    uid: u16,
    app: String,
    internet: bool,
    origin: String,
    requests: u32,
    replies: u32,
    stopped: AtomicBool,
}

// Thread and Connection callbacks take no arguments. Publish one immutable
// binding per launcher. Never reassign it to a different app or user.
static ACTIVE: AtomicPtr<Broker> = AtomicPtr::new(core::ptr::null_mut());

fn active() -> Option<&'static Broker> {
    // SAFETY: only a leaked, fully initialized Box is published, once.
    unsafe { ACTIVE.load(Ordering::Acquire).as_ref() }
}

fn wanted() -> bool {
    let Some(b) = active() else { return false };
    if b.stopped.load(Ordering::Acquire) || !b.internet || process::getuid() != b.uid {
        return false;
    }
    let caps = process::get_capabilities();
    let grant = permissions::perm_check(&b.app, 0);
    caps != u32::MAX && grant != u32::MAX && caps & grant & NETWORK != 0
}

fn serve() {
    if let Some(b) = active() {
        b.run();
        ipc::pipe_set_eof(b.replies);
    }
}

impl Broker {
    fn run(&self) -> Option<()> {
        let mut buf = [0; 8192];
        let mut frames = Frames::default();
        let mut total = 0;
        let mut started = 0;
        while !self.stopped.load(Ordering::Acquire) {
            if total != 0 && sys::uptime_ms().wrapping_sub(started) >= 15000 {
                return None;
            }
            let n = ipc::pipe_read(self.requests, &mut buf) as usize;
            if n == 0 {
                process::sleep(5);
                continue;
            }
            if total == 0 {
                started = sys::uptime_ms();
            }
            frames.add(buf.get(..n)?);
            total += n;
            // The service only writes complete requests fitting one empty pipe.
            if total > 256 * 1024 {
                return None;
            }
            let Some(frame) = frames.next().ok()? else {
                continue;
            };
            if total != HEADER + frame.content.len() {
                return None;
            }
            total = 0;
            let req = Request::read(&frame).ok()?;
            let allowed = wanted();
            println!("AXE_WEB_ALLOWED {}", allowed);
            let reply = if req.url.starts_with(&self.origin)
                && req.url.bytes().all(|c| c.is_ascii_graphic() && c != b'\\')
                && allowed
            {
                http::exchange(req, wanted)
            } else {
                None
            }
            .unwrap_or_else(|| Response { status: 0, headers: Vec::new(), body: Vec::new() });
            println!("AXE_WEB_REPLY {}", reply.status);
            let bytes = reply.frame(frame.task).bytes()?;
            let mut rest = bytes.as_slice();
            while !rest.is_empty() {
                if self.stopped.load(Ordering::Acquire)
                    || sys::uptime_ms().wrapping_sub(started) >= 15000
                    || (reply.status != 0 && !wanted())
                {
                    return None;
                }
                let n = ipc::pipe_write(self.replies, rest) as usize;
                if n == 0 {
                    process::sleep(5);
                }
                rest = rest.get(n..)?;
            }
        }
        Some(())
    }
}

pub(super) struct Service {
    child: u32,
    worker: Option<process::Thread>,
    pipes: Option<(Pipe, Pipe)>,
}

impl Service {
    pub(super) fn start(args: &mut String, online: i32, installed: Option<&Record>) -> Option<Self> {
        let uid = process::getuid();
        if option_env!("ANYOS_AXE_TEST_WEBVIEW") != Some("1") || uid == 0 {
            return None;
        }
        let name = name()?;
        let command = format!("webview @{name}");
        let mut service = Self { child: 0, worker: None, pipes: None };
        service.child = if let Some(port) = option_env!("ANYOS_AXE_TEST_WEB_PORT") {
            let port = port.parse::<core::num::NonZeroU16>().ok()?;
            let record = installed?;
            let app = crate::store::desktop::permission_path(record)?;
            if !ACTIVE.load(Ordering::Acquire).is_null() {
                return None;
            }
            let (requests, replies) = service.pipes.insert((Pipe::new()?, Pipe::new()?));
            let broker = Box::leak(Box::new(Broker {
                uid,
                app,
                internet: record.internet,
                origin: format!("http://10.0.2.2:{port}/"),
                requests: requests.0,
                replies: replies.0,
                stopped: AtomicBool::new(false),
            }));
            ACTIVE.compare_exchange(core::ptr::null_mut(), broker, Ordering::Release, Ordering::Relaxed).ok()?;
            service.worker = Some(process::Thread::spawn_with_stack(serve, 1024 * 1024, "axe-web-broker").ok()?);
            println!("AXE_WEB_INTERNET {}", broker.internet);
            process::spawn_streams(PROGRAM, &format!("{command} --broker"), broker.requests, broker.replies)
        } else {
            if online != 0 || anyos_std::net::is_nic_available() {
                return None;
            }
            process::spawn(PROGRAM, &command)
        };
        if matches!(service.child, 0 | u32::MAX) {
            return None;
        }
        args.push_str(&format!(" +WEB={name}"));
        Some(service)
    }
}

impl Drop for Service {
    fn drop(&mut self) {
        if let Some(worker) = self.worker.take() {
            if let Some(b) = active() {
                b.stopped.store(true, Ordering::Release);
            }
            worker.join();
        }
        if matches!(self.child, 0 | u32::MAX) {
            return;
        }
        // The service checks for its last disconnected client on a timer.
        // Give it time to release the pages and exit before forcing shutdown.
        let start = sys::uptime_ms();
        while process::try_waitpid(self.child) == process::STILL_RUNNING {
            if sys::uptime_ms().wrapping_sub(start) >= 250 {
                println!("AXE_WEB_FORCE_STOP {}", self.child);
                process::kill(self.child);
                process::waitpid(self.child);
                break;
            }
            process::sleep(5);
        }
    }
}
