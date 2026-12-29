//! For synthetic tests with a launcher on an isolated guest. The client
//! socket carries page commands and cannot install a transport.
use anyos_std::{fs, process, sys};
use core::sync::atomic::{AtomicU32, Ordering};
use libwebpage::{exchange, Broker};
use libwebwire::{broker::{Request, Response}, Frames, HEADER};

static OUTPUT: AtomicU32 = AtomicU32::new(u32::MAX);

pub fn start() -> Broker {
    if fs::isatty(0) != 0 || fs::isatty(1) != 0 {
        process::exit(1);
    }
    let Some(fd) = anyos_std::ipc::take_output_stream() else { process::exit(1) };
    OUTPUT.store(fd, Ordering::Relaxed);
    fs::set_fd_nonblock(0, true);
    |request| exchange(request, send)
}

fn send(request: Request) -> Option<Response> {
    // Single event loop, one outstanding request. Zero also keeps the
    // stream closed after a framing error, timeout or lost peer.
    static NEXT: AtomicU32 = AtomicU32::new(1);
    let task = NEXT.load(Ordering::Relaxed);
    if task == 0 {
        return None;
    }
    let bytes = request.frame(task).bytes()?;
    // A native stdout write waits for space. Fit even a whole request in
    // the empty launcher pipe before waiting for a response.
    if bytes.len() > 256 * 1024 {
        return None;
    }
    NEXT.compare_exchange(task, 0, Ordering::Relaxed, Ordering::Relaxed).ok()?;
    let mut rest = bytes.as_slice();
    while !rest.is_empty() {
        let written = fs::write(OUTPUT.load(Ordering::Relaxed), rest) as usize;
        if written == 0 {
            return None;
        }
        rest = rest.get(written..)?;
    }
    let started = sys::uptime_ms();
    let mut frames = Frames::default();
    let mut total = 0;
    let mut buffer = [0; 4096];
    while sys::uptime_ms().wrapping_sub(started) < 15_000 {
        match fs::read_nonblock(0, &mut buffer) {
            -11 => process::sleep(2),
            n if n > 0 => {
                total += n as usize;
                frames.add(&buffer[..n as usize]);
                if let Some(frame) = frames.next().ok()? {
                    if frame.task != task || total != HEADER + frame.content.len() {
                        return None;
                    }
                    let reply = Response::read(&frame).ok()?;
                    NEXT.store(task.wrapping_add(1), Ordering::Relaxed);
                    return Some(reply);
                }
            }
            _ => return None,
        }
    }
    None
}
