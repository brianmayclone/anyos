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
mod driver;
use driver::Driver;
const DEFAULT: &str = "/System/etc/printer.conf";
use anyos_std::printing::ipp;
mod queue;
anyos_std::entry!(main);

struct Delivery {
    printer: Driver,
    id: u32,
    document: queue::Document,
    stop: queue::Stop,
}
static INBOX: AtomicPtr<Delivery> = AtomicPtr::new(core::ptr::null_mut());
static DELIVERED: AtomicBool = AtomicBool::new(false);

fn main() {
    if process::getuid() != 0 {
        return;
    }
    let mut args = [0u8; anyos_std::process::ARGS_MAX];
    let command = process::args(&mut args).trim();
    let mut svc = libsvc::ServiceLifecycle::connect("spoold").ok();
    if let Some(s) = svc.as_mut() {
        let _ = s.notify_starting();
    }
    let mut address = if command.is_empty() {
        anyos_std::fs::read_to_string(DEFAULT).unwrap_or_default()
    } else {
        command.strip_prefix("--ipp ").unwrap_or("").into()
    };
    let mut printer = Driver::parse(address.trim());
    if !command.is_empty() && printer.is_none() {
        if let Some(s) = svc.as_mut() {
            let _ = s.notify_failed("Invalid printer endpoint");
        }
        return;
    }
    let mut seed = [0u8; 4];
    sys::random(&mut seed);
    let mut queue = queue::Queue::new(u32::from_le_bytes(seed), printer.is_some());
    queue.reconfigure(
        printer.is_some(),
        printer.as_ref().is_some_and(Driver::text),
    );
    let mut buf = alloc::vec![0;protocol::MAX_REQUEST+6];
    let mut worker: Option<(u32, process::Thread)> = None;
    let mut ready = false;
    let mut idle_since = sys::uptime_ms();
    loop {
        let now = sys::uptime_ms();
        queue.stoppable = matches!(printer, Some(Driver::Usb(..)));
        let Ok(served) = printing::serve(&mut buf, |uid, msg| {
            if msg == [protocol::GET_PRINTER] {
                let mut result = alloc::vec![0];
                result.extend_from_slice(address.trim().as_bytes());
                return result;
            }
            if msg.first() == Some(&protocol::SET_PRINTER) {
                use protocol::*;
                let error = |n| alloc::vec![n];
                if uid != 0 || !command.is_empty() {
                    return error(ADMIN_REQUIRED);
                }
                let Ok(uri) = core::str::from_utf8(&msg[1..]) else {
                    return error(BAD_ADDRESS);
                };
                if uri.len() > 240 {
                    return error(BAD_ADDRESS);
                }
                let next = Driver::parse(uri);
                if next.is_none() && !uri.is_empty() {
                    return error(BAD_ADDRESS);
                }
                if let Some(Driver::Usb(id, _)) = &next {
                    if printing::usb_printers().iter().filter(|n| *n == id).count() != 1 {
                        return error(BAD_ADDRESS);
                    }
                }
                if !queue.reconfigure(next.is_some(), next.as_ref().is_some_and(Driver::text)) {
                    return error(BUSY);
                }
                if anyos_std::fs::write_bytes(DEFAULT, uri.as_bytes()).is_err() {
                    queue.reconfigure(
                        printer.is_some(),
                        printer.as_ref().is_some_and(Driver::text),
                    );
                    return error(PERSIST_FAILED);
                }
                printer = next;
                address = uri.into();
                return error(0);
            }
            queue.handle(uid, msg, now)
        }) else {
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
                queue.finish(
                    *id,
                    DELIVERED.load(Ordering::Acquire),
                    matches!(printer, Some(Driver::Ipp(..))),
                    now,
                );
                worker = None;
            }
        }
        if worker.is_none() {
            if let Some((id, document, stop)) = queue.start(now) {
                let item = Box::new(Delivery {
                    printer: printer.as_ref().unwrap().clone(),
                    id,
                    document,
                    stop,
                });
                DELIVERED.store(false, Ordering::Relaxed);
                INBOX.store(Box::into_raw(item), Ordering::Release);
                match process::Thread::spawn_with_stack(deliver, 256 * 1024, "printer") {
                    Ok(t) => worker = Some((id, t)),
                    Err(_) => {
                        drop(take_delivery());
                        queue.finish(id, false, false, now);
                    }
                }
            }
        }
        let uploading = queue.uploading();
        let now = sys::uptime_ms();
        if served || uploading || worker.is_some() {
            idle_since = now;
        }
        if !served {
            process::sleep(if uploading { 2 } else { idle_delay(now.wrapping_sub(idle_since)) });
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
    let id = (item.id & 0x7fff_ffff).max(1);
    let rendered;
    let data = if item.printer.text() {
        let encode = match item.printer.format() {
            ipp::Format::PostScript => driver::postscript,
            ipp::Format::Pcl5 => driver::pcl5,
            ipp::Format::Pdf => return,
        };
        let Some(encoded) = encode(&item.document.0) else {
            return;
        };
        rendered = queue::Document(encoded);
        rendered.0.as_slice()
    } else {
        item.document.0.as_slice()
    };
    let (ip, port, header) = match &item.printer {
        Driver::Usb(device, _) => {
            let sent = printing::usb_send(*device, data, || item.stop.asked());
            DELIVERED.store(sent, Ordering::Release);
            return;
        }
        Driver::Socket(ip, port, _) => (*ip, *port, alloc::vec![]),
        Driver::Ipp(p, format) => {
            let Some(ip) = p.resolve(net::dns) else {
                return;
            };
            // The configured queue may point at a different printer now.
            if *format == ipp::Format::Pcl5 && !printing::probe_resolved(p, ip).is_ok_and(|a| a.pcl)
            {
                return;
            }
            (ip, p.port, p.header(id, data.len(), *format))
        }
    };
    let sock = net::tcp_connect(&ip, port, 3000);
    if sock == u32::MAX {
        return;
    }
    let accepted = submit(sock, id, &header, data);
    net::tcp_close(sock);
    DELIVERED.store(accepted, Ordering::Release);
}

fn submit(sock: u32, id: u32, header: &[u8], data: &[u8]) -> bool {
    let start = sys::uptime_ms();
    for mut bytes in [header, data] {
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
    if header.is_empty() {
        return true;
    }
    printing::read_ipp(sock, id, start, 60_000).is_ok_and(|a| a.job)
}

fn idle_delay(quiet_ms: u32) -> u32 {
    match quiet_ms {
        0..=1999 => 30,
        2000..=2249 => 60,
        2250..=2499 => 120,
        _ => 180,
    }
}
