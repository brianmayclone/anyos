// SPDX-License-Identifier: MIT
#![no_std]
#![no_main]
use alloc::boxed::Box;
use anyos_std::{
    net,
    printing::{self, protocol},
    process, sys,
};
use core::sync::atomic::{AtomicBool, AtomicPtr, Ordering};
mod ipp;
mod queue;
anyos_std::entry!(main);

struct Delivery {
    printer: ipp::Printer,
    id: u32,
    document: queue::Document,
}
static INBOX: AtomicPtr<Delivery> = AtomicPtr::new(core::ptr::null_mut());
static ACCEPTED: AtomicBool = AtomicBool::new(false);

fn main() {
    if process::getuid() != 0 {
        return;
    }
    let mut args = [0; 512];
    let command = process::args(&mut args).trim();
    let mut svc = libsvc::ServiceLifecycle::connect("spoold").ok();
    if let Some(s) = svc.as_mut() {
        let _ = s.notify_starting();
    }
    let printer = command.strip_prefix("--ipp ").and_then(ipp::Printer::parse);
    if !command.is_empty() && printer.is_none() {
        if let Some(s) = svc.as_mut() {
            let _ = s.notify_failed("Invalid printer endpoint");
        }
        return;
    }
    let mut seed = [0u8; 4];
    sys::random(&mut seed);
    let mut queue = queue::Queue::new(u32::from_le_bytes(seed), printer.is_some());
    let mut buf = alloc::vec![0;protocol::MAX_REQUEST+6];
    let mut worker: Option<(u32, process::Thread)> = None;
    let mut ready = false;
    loop {
        let now = sys::uptime_ms();
        let Ok(served) = printing::serve(&mut buf, |uid, msg| queue.handle(uid, msg, now)) else {
            if let Some(s) = svc.as_mut() {
                let _ = s.notify_failed("Cannot receive print requests");
            }
            return;
        };
        if !ready {
            anyos_std::println!("spoold: ready");
            if let Some(s) = svc.as_mut() {
                let _ = s.notify_ready();
                let _ = s.set_health("ready");
            }
            ready = true;
        }
        queue.expire(now);
        if let Some((id, thread)) = worker.as_mut() {
            if thread.try_join().is_some() {
                queue.finish(*id, ACCEPTED.load(Ordering::Acquire), now);
                worker = None;
            }
        }
        if worker.is_none() {
            if let Some((id, document)) = queue.start(now) {
                let item = Box::new(Delivery {
                    printer: printer.as_ref().unwrap().clone(),
                    id,
                    document,
                });
                ACCEPTED.store(false, Ordering::Relaxed);
                INBOX.store(Box::into_raw(item), Ordering::Release);
                match process::Thread::spawn_with_stack(deliver, 256 * 1024, "ipp") {
                    Ok(t) => worker = Some((id, t)),
                    Err(_) => {
                        drop(take_delivery());
                        queue.finish(id, false, now);
                    }
                }
            }
        }
        if !served {
            process::sleep(if queue.uploading() { 2 } else { 30 });
        }
    }
}

// One producer, at most one network worker. Only the thread taking the
// non-null pointer owns the box. Failed spawns return it to the producer.
fn take_delivery() -> Option<Box<Delivery>> {
    let ptr = INBOX.swap(core::ptr::null_mut(), Ordering::Acquire);
    if ptr.is_null() {
        None
    } else {
        Some(unsafe { Box::from_raw(ptr) })
    }
}
fn deliver() {
    let Some(item) = take_delivery() else { return };
    let sock = net::tcp_connect(&item.printer.ip, item.printer.port, 3000);
    if sock == u32::MAX {
        return;
    }
    let accepted = submit(sock, &item);
    net::tcp_close(sock);
    ACCEPTED.store(accepted, Ordering::Release);
}

fn submit(sock: u32, item: &Delivery) -> bool {
    let id = (item.id & 0x7fff_ffff).max(1);
    let header = item.printer.prefix(id, item.document.0.len());
    let start = sys::uptime_ms();
    for mut bytes in [header.as_slice(), item.document.0.as_slice()] {
        while !bytes.is_empty() {
            if sys::uptime_ms().wrapping_sub(start) > 60_000 {
                return false;
            }
            let n = net::tcp_send(sock, &bytes[..bytes.len().min(protocol::CHUNK)]) as usize;
            if n == 0 || n > bytes.len() {
                return false;
            }
            bytes = &bytes[n..];
        }
    }
    let mut buf = [0; 16384];
    let mut used = 0;
    while used < buf.len() && sys::uptime_ms().wrapping_sub(start) < 60_000 {
        match net::tcp_recv_available(sock) {
            0 => {
                process::sleep(5);
                continue;
            }
            n if n >= u32::MAX - 1 => return false,
            _ => {}
        }
        let n = net::tcp_recv(sock, &mut buf[used..]) as usize;
        if n == 0 || n > buf.len() - used {
            return false;
        }
        used += n;
        if let Some(accepted) = ipp::response(&buf[..used], id) {
            return accepted;
        }
    }
    false
}
