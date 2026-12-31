// SPDX-License-Identifier: MIT
//! Per-user access to the central, in-memory print queue. Submissions are
//! held locally until an explicit release request. No client chooses a host.
use crate::raw::{syscall4, SYS_PRINT_RPC};
use alloc::{vec, vec::Vec};
#[doc(hidden)]
pub mod ipp;
pub mod discovery;
mod feed;
#[doc(hidden)]
pub mod protocol;
pub use protocol::State;
use protocol::*;

pub const MAX_PDF_BYTES: usize = LIMIT;
#[derive(Clone, Copy, Debug)]
pub struct Job {
    pub id: u32,
    pub size: u32,
    pub state: State,
}

fn send(op: u64, ticket: u32, bytes: &[u8]) -> u32 {
    syscall4(
        SYS_PRINT_RPC,
        op,
        ticket as u64,
        bytes.as_ptr() as u64,
        bytes.len() as u64,
    )
}

fn receive(op: u64, ticket: u32, bytes: &mut [u8]) -> u32 {
    syscall4(
        SYS_PRINT_RPC,
        op,
        ticket as u64,
        bytes.as_mut_ptr() as u64,
        bytes.len() as u64,
    )
}

fn call(data: &[u8]) -> Result<Vec<u8>, &'static str> {
    let ticket = send(1, 0, data);
    if matches!(ticket, 0 | u32::MAX) {
        return Err("Print queue unavailable or busy");
    }
    let mut reply = [0u8; 1024];
    let start = crate::sys::uptime_ms();
    while crate::sys::uptime_ms().wrapping_sub(start) < 3500 {
        let n = receive(4, ticket, &mut reply) as usize;
        if n > reply.len() {
            break;
        }
        if n > 0 {
            return match reply[0] {
                0 => Ok(reply[1..n].to_vec()),
                BUSY => Err("Print queue capacity reached"),
                NO_QUEUE => Err("No printer configured"),
                UNKNOWN => Err("Unknown print job"),
                WRONG_STATE => Err("Job state does not allow this action"),
                ADMIN_REQUIRED => Err("Administrator account required"),
                MISMATCH => Err("Select the correct printer driver for this document"),
                BAD_ADDRESS => Err("Invalid or unavailable printer address"),
                PERSIST_FAILED => Err("Cannot save the printer settings"),
                _ => Err("Invalid or incomplete print job"),
            };
        }
        crate::process::sleep(2);
    }
    send(5, ticket, &[]);
    Err("Spooler timed out. Check job status before retrying")
}

fn request(op: u8, id: u32) -> Result<Vec<u8>, &'static str> {
    let mut header = [op; 5];
    header[1..].copy_from_slice(&id.to_le_bytes());
    call(&header)
}

/// Stage a PDF in the caller's queue. No pathname or account details leave
/// the caller. Success means held, not delivered.
pub fn submit_pdf(pdf: &[u8]) -> Result<u32, &'static str> {
    if pdf.len() > LIMIT || !pdf.starts_with(b"%PDF-") {
        return Err("Expected PDF up to 8 MiB");
    }
    submit(BEGIN, pdf)
}
/// Stage printable Latin-1 text for the built-in PostScript driver.
pub fn submit_text(text: &str) -> Result<u32, &'static str> {
    if text.is_empty() || text.len() > TEXT_LIMIT {
        return Err("Expected text up to 256 KiB");
    }
    submit(BEGIN_TEXT, text.as_bytes())
}
fn submit(op: u8, pdf: &[u8]) -> Result<u32, &'static str> {
    let reply = request(op, pdf.len() as u32)?;
    let id = u32::from_le_bytes(
        reply
            .as_slice()
            .try_into()
            .map_err(|_| "Invalid spooler reply")?,
    );
    let mut msg = vec![APPEND; 5];
    msg.reserve_exact(CHUNK);
    msg[1..].copy_from_slice(&id.to_le_bytes());
    for block in pdf.chunks(CHUNK) {
        msg.extend_from_slice(block);
        let result = call(&msg);
        msg[5..].fill(0);
        msg.truncate(5);
        if let Err(e) = result {
            let _ = cancel(id);
            return Err(e);
        }
    }
    if let Err(e) = request(COMMIT, id) {
        let _ = cancel(id);
        return Err(e);
    }
    Ok(id)
}

pub fn jobs() -> Result<Vec<Job>, &'static str> {
    let bytes = call(&[LIST])?;
    if bytes.len() % 9 != 0 {
        return Err("Malformed job list");
    }
    bytes
        .chunks_exact(9)
        .map(|p| {
            Ok(Job {
                id: u32::from_le_bytes(p[..4].try_into().unwrap()),
                size: u32::from_le_bytes(p[4..8].try_into().unwrap()),
                state: State::from_code(p[8]).ok_or("Malformed job state")?,
            })
        })
        .collect()
}

/// Release a held job to the system-configured printer.
pub fn release(id: u32) -> Result<(), &'static str> {
    request(RELEASE, id).map(|_| ())
}
/// Discard a pending job or forget its result. A printer at USB gets no more of
/// a job that it already prints. Sending to others cannot be undone.
pub fn cancel(id: u32) -> Result<(), &'static str> {
    request(CANCEL, id).map(|_| ())
}

#[doc(hidden)]
pub fn serve(buf: &mut [u8], handle: impl FnOnce(u16, &[u8]) -> Vec<u8>) -> Result<bool, ()> {
    let n = receive(3, 0, buf) as usize;
    if n == 0 {
        return Ok(false);
    }
    if n < 7 || n > buf.len() {
        return Err(());
    }
    let ticket = u32::from_le_bytes(buf[..4].try_into().unwrap());
    let uid = u16::from_le_bytes(buf[4..6].try_into().unwrap());
    let response = handle(uid, &buf[6..n]);
    buf[..n].fill(0);
    send(6, ticket, &response);
    Ok(true)
}

/// Configure the system default. Empty disconnects the printer.
pub fn configure(endpoint: &str) -> Result<(), &'static str> {
    if let Some(addr) = endpoint.strip_prefix("pcl5+ipp://") {
        if crate::process::getuid() != 0 {
            return Err("Administrator account required");
        }
        if !probe(&alloc::format!("ipp://{}", addr))?.pcl {
            return Err("Printer does not advertise PCL");
        }
    }
    let mut message = vec![SET_PRINTER];
    message.extend_from_slice(endpoint.as_bytes());
    call(&message).map(|_| ())
}
pub fn printer() -> Result<alloc::string::String, &'static str> {
    alloc::string::String::from_utf8(call(&[GET_PRINTER])?).map_err(|_| "Invalid printer reply")
}
/// USB class 7 devices, identified by vendor and product. Repeated IDs
/// indicate indistinguishable printers and cannot receive jobs.
pub fn usb_printers() -> Vec<u32> {
    let mut buf = [0; 128];
    let count = receive(7, 0, &mut buf) as usize;
    if count > buf.len() || count % 4 != 0 {
        return Vec::new();
    }
    buf[..count]
        .chunks_exact(4)
        .map(|v| u32::from_le_bytes(v.try_into().unwrap()))
        .collect()
}
#[doc(hidden)]
pub fn usb_send(id: u32, data: &[u8], stop: impl FnMut() -> bool) -> bool {
    let send = |part: &[u8]| Some(send(8, id, part)).filter(|n| *n != u32::MAX).map(|n| n as usize);
    feed::feed(data, send, crate::sys::uptime_ms, stop, || crate::process::sleep(200))
}

/// Ask only the selected destination about its document formats. This sends
/// no job and does not change any system settings. Run on a worker thread.
pub fn probe(uri: &str) -> Result<ipp::Attributes, &'static str> {
    use crate::net;
    let p = ipp::Printer::parse(uri).ok_or("Invalid IPP address")?;
    let ip = p.resolve(net::dns).ok_or("Cannot resolve printer name")?;
    probe_resolved(&p, ip)
}

/// Allow the spooler to check the same resolved address it will send to.
#[doc(hidden)]
pub fn probe_resolved(p: &ipp::Printer, ip: [u8; 4]) -> Result<ipp::Attributes, &'static str> {
    use crate::{net, sys};
    let id = (sys::uptime_ms() & 0x7fff_ffff).max(1);
    let request = p.query(id);
    let sock = net::tcp_connect(&ip, p.port, 3000);
    if sock == u32::MAX {
        return Err("Cannot connect to printer");
    }
    let result = (|| {
        let mut bytes = request.as_slice();
        while !bytes.is_empty() {
            let n = net::tcp_send(sock, bytes) as usize;
            if n == 0 || n > bytes.len() {
                return Err("Cannot send printer query");
            }
            bytes = &bytes[n..];
        }
        read_ipp(sock, id, sys::uptime_ms(), 5000)
    })();
    net::tcp_close(sock);
    result
}

/// Select a printer language after a capability query. Preserve the previous
/// destination when the printer does not advertise an implemented format.
pub fn configure_ipp(uri: &str) -> Result<ipp::Attributes, &'static str> {
    let formats = probe(uri)?;
    if formats.pdf {
        configure(uri)?;
    } else if formats.postscript {
        configure(&alloc::format!("ps+{}", uri))?;
    } else {
        return Err("Printer reports no PDF or PostScript support");
    }
    Ok(formats)
}

#[doc(hidden)]
pub fn read_ipp(
    sock: u32,
    id: u32,
    start: u32,
    timeout: u32,
) -> Result<ipp::Attributes, &'static str> {
    use crate::{net, process, sys};
    let mut buf = [0; 16384];
    let mut used = 0;
    while used < buf.len() && sys::uptime_ms().wrapping_sub(start) < timeout {
        match net::tcp_recv_available(sock) {
            0 => {
                process::sleep(5);
                continue;
            }
            n if n >= u32::MAX - 1 => return Err("Printer disconnected"),
            _ => {}
        }
        let n = net::tcp_recv(sock, &mut buf[used..]) as usize;
        if n == 0 || n > buf.len() - used {
            return Err("Printer disconnected");
        }
        used += n;
        if let Some(accepted) = ipp::attributes(&buf[..used], id) {
            return accepted.map_err(|_| "Invalid IPP response");
        }
    }
    Err("No IPP response")
}
