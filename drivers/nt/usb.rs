// SPDX-License-Identifier: MIT
//! USB devices behind a Windows driver.
//!
//! Vendor drivers for Bluetooth sit between the USB bus and the Bluetooth part
//! of Windows. They load the firmware and pass everything else on. Here the
//! bus is an engine thread that uses the USB core of anyOS, and the part above
//! is the Bluetooth stack of anyOS, which sends the same requests as Windows.
use super::{
    context::{self, Domain},
    memory::{self, Run},
    storport::{field, set},
    wdf::Host,
};
use crate::{
    drivers::{
        pci::PciDevice,
        usb::{self, xhci, ControllerType, SetupPacket, UsbDevice},
    },
    sync::spinlock::Spinlock,
    task::scheduler,
};
use alloc::{boxed::Box, collections::VecDeque, string::String, vec::Vec};
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

/// USB devices appear among the PCI devices of this module on a bus that no
/// computer has.
const BUS: u8 = 0xff;
pub(super) fn is(p: &PciDevice) -> bool {
    p.bus == BUS
}
fn entry(dev: &UsbDevice) -> PciDevice {
    PciDevice {
        bus: BUS,
        device: dev.address,
        function: 0,
        vendor_id: dev.vendor_id,
        device_id: dev.product_id,
        // Revision of the device in the place of the board
        subsystem: Some([dev.device_revision, 0]),
        class_code: dev.interfaces.first().map_or(dev.class, |i| i.class),
        subclass: 0,
        prog_if: 0,
        revision_id: 0,
        header_type: 0,
        interrupt_line: 0,
        interrupt_pin: 0,
        bars: [0; 6],
    }
}
/// Bluetooth adapters, the kind that this module serves
pub(super) fn devices() -> Vec<PciDevice> {
    let all = usb::devices();
    all.iter().filter(|d| suitable(d)).map(entry).collect()
}
fn suitable(dev: &UsbDevice) -> bool {
    let radio = |i: &usb::UsbInterface| (i.class, i.subclass, i.protocol) == (0xe0, 1, 1);
    dev.controller == ControllerType::Xhci && dev.interfaces.first().is_some_and(radio)
}
/// Identifiers from the most exact one, as Windows lists them
pub(super) fn ids(p: &PciDevice) -> [String; 4] {
    let own = alloc::format!("USB\\VID_{:04X}&PID_{:04X}", p.vendor_id, p.device_id);
    let revision = p.subsystem.map_or(0, |s| s[0]);
    // The radio is the first function of devices with several.
    let exact = alloc::format!("{own}&REV_{revision:04X}");
    [alloc::format!("{exact}&MI_00"), alloc::format!("{own}&MI_00"), exact, own]
}

// ---- requests in the format of Windows --------------------------------------------------
pub(super) const FAILED: u32 = 0xc000_0001;
const CANCELLED: u32 = 0xc000_0120;
const SELECT: u16 = 0;
const CLASS_DEVICE: u16 = 0x1a;
const CLASS_INTERFACE: u16 = 0x1b;
const TRANSFER: u16 = 9;
const DESCRIPTOR: u16 = 0x0b;

pub(super) enum What {
    Control([u8; 8]),
    Transfer(u8),
    Nothing,
}
pub(super) struct Op {
    pub(super) id: u64,
    pub(super) what: What,
    pub(super) data: u64,
    pub(super) len: usize,
}
/// Memory for output, and the longest transfer in several pieces of it
const PIECE: usize = 65536;
const MOST: usize = 1 << 20;
/// Handle of a pipe, as the driver compares it
pub(super) fn pipe_handle(endpoint: u8) -> u64 {
    0xffff_f0f0_0000_0000 | u64::from(endpoint)
}
unsafe fn buffer(urb: *const u8) -> (u64, usize) {
    let (data, mdl, len): (u64, *const u8, u32) = (field(urb, 0x28), field(urb, 0x30), field(urb, 0x24));
    // A memory list names the mapped address of its pages.
    let data = if data == 0 && !mdl.is_null() { field(mdl, 0x18) } else { data };
    (data, if data == 0 { 0 } else { len as usize })
}
/// What a request asks of the bus. None if anyOS has no such function.
pub(super) unsafe fn parse(engine: &Engine, urb: *mut u8, id: u64) -> Option<Op> {
    let function: u16 = field(urb, 2);
    let (data, len) = match function {
        8 | 9 | 0x0b | 0x32 | 0x13..=0x15 | 0x17..=0x1c | 0x1f | 0x20..=0x22 => buffer(urb),
        _ => (0, 0),
    };
    let length = (len as u16).to_le_bytes();
    let what = match function {
        SELECT => {
            select(engine, urb);
            What::Nothing
        }
        // Another setting of one interface, such as for sound
        1 => {
            fill(engine, urb, 0x20);
            let (number, alternate): (u8, u8) = (field(urb, 0x22), field(urb, 0x23));
            What::Control([1, 0x0b, alternate, 0, number, 0, 0, 0])
        }
        2 => {
            engine.abort(field::<u64>(urb, 0x18) as u8);
            What::Nothing
        }
        // Reset and clear a pipe
        0x1e | 0x30 | 0x31 => What::Nothing,
        8 | 0x32 => {
            let mut setup = [0u8; 8];
            setup.as_mut_ptr().copy_from_nonoverlapping(urb.add(0x80), 8);
            setup[6..].copy_from_slice(&length);
            What::Control(setup)
        }
        TRANSFER => What::Transfer(field::<u64>(urb, 0x18) as u8),
        DESCRIPTOR => {
            let (index, kind): (u8, u8) = (field(urb, 0x82), field(urb, 0x83));
            let language: [u8; 2] = field(urb, 0x84);
            What::Control([0x80, 6, index, kind, language[0], language[1], length[0], length[1]])
        }
        // Status of the device, an interface or an endpoint
        0x13..=0x15 => {
            let index: [u8; 2] = field(urb, 0x88);
            let kind = 0x80 | (function - 0x13) as u8;
            What::Control([kind, 0, 0, 0, index[0], index[1], length[0], length[1]])
        }
        // Vendor and class requests to device, interface, endpoint and others
        0x17..=0x1c | 0x1f | 0x20..=0x22 => {
            let kind = match function {
                0x17 => 0x40,
                0x18 => 0x41,
                0x19 => 0x42,
                0x1a => 0x20,
                0x1b => 0x21,
                0x1c => 0x22,
                0x1f => 0x23,
                0x20 => 0x43,
                _ => return None,
            };
            let input = field::<u32>(urb, 0x20) as u8 & 1;
            let (request, value, index): (u8, [u8; 2], [u8; 2]) =
                (field(urb, 0x81), field(urb, 0x82), field(urb, 0x84));
            What::Control([
                kind | input << 7, request, value[0], value[1], index[0], index[1], length[0], length[1],
            ])
        }
        _ => {
            crate::serial_println!("NT driver: USB request {:#x} is not supported", function);
            return None;
        }
    };
    Some(Op { id, what, data, len })
}
/// The bus is configured already. Fill in the handles and properties.
pub(super) unsafe fn select(engine: &Engine, urb: *mut u8) {
    set(urb, 0x20, 0xffff_f0f0_0000_1000u64);
    fill(engine, urb, 0x28);
}
/// Describe the interfaces that a request lists from `at` on.
unsafe fn fill(engine: &Engine, urb: *mut u8, mut at: usize) {
    let end = usize::from(field::<u16>(urb, 0));
    while at + 0x18 <= end {
        let info = urb.add(at);
        let (bytes, number, alternate): (u16, u8, u8) = (field(info, 0), field(info, 2), field(info, 3));
        if bytes < 0x18 {
            break;
        }
        let found = engine.device.interfaces.iter().find(|i| (i.number, i.alternate) == (number, alternate));
        if let Some(i) = found {
            set(info, 4, [i.class, i.subclass, i.protocol]);
            set(info, 8, 0xffff_f0f0_0000_2000u64 | u64::from(number));
            let room = (usize::from(bytes) - 0x18) / 0x18;
            let count = i.endpoints.len().min(room);
            set(info, 0x10, count as u32);
            for (n, e) in i.endpoints.iter().take(count).enumerate() {
                let pipe = info.add(0x18 + n * 0x18);
                set(pipe, 0, e.max_packet_size);
                set(pipe, 2, e.address);
                set(pipe, 3, e.interval);
                set(pipe, 4, u32::from(e.attributes & 3));
                set(pipe, 8, pipe_handle(e.address));
            }
        }
        at += usize::from(bytes);
    }
}
/// Result in the request itself
pub(super) unsafe fn finish(urb: *mut u8, status: u32, len: usize) {
    set(urb, 4, if status == 0 { 0 } else { 0xc000_0004u32 });
    if matches!(field::<u16>(urb, 2), 8 | 9 | 0x0b | 0x32 | 0x13..=0x15 | 0x17..=0x1c | 0x1f | 0x20) {
        set(urb, 0x24, len as u32);
    }
}

// ---- the bus --------------------------------------------------------------------------------
pub(super) struct Engine {
    pub(super) device: UsbDevice,
    domain: &'static Domain,
    ops: Spinlock<VecDeque<Op>>,
    /// Transfers that somebody still waits for
    live: Spinlock<Vec<u64>>,
    done: Spinlock<VecDeque<(u64, u32, usize)>>,
    /// Requests of the Bluetooth stack on their way to the driver
    pub(super) jobs: Spinlock<VecDeque<(u64, u64)>>,
    results: Spinlock<Vec<(u64, u32)>>,
    /// Endpoint, number and memory of input that the stack waits for
    inputs: Spinlock<Vec<(u8, u64, u64)>>,
    /// Output that nobody waits for: a command, and a data packet
    command: Spinlock<Option<(u64, u64)>>,
    output: Spinlock<Option<(u64, u64)>>,
    ready: AtomicBool,
}
static ENGINES: Spinlock<Vec<&'static Engine>> = Spinlock::new(Vec::new());
static STARTS: Spinlock<Vec<&'static Engine>> = Spinlock::new(Vec::new());
static NUMBER: AtomicU64 = AtomicU64::new(1);
/// A number for a request that somebody waits for
pub(super) fn number() -> u64 {
    NUMBER.fetch_add(1, Ordering::Relaxed)
}
/// Devices whose driver is being started
static CLAIMED: Spinlock<Vec<u8>> = Spinlock::new(Vec::new());

impl Engine {
    pub(super) fn submit(&self, op: Op) {
        self.live.lock().push(op.id);
        self.ops.lock().push_back(op);
    }
    pub(super) fn forget(&self, id: u64) {
        self.live.lock().retain(|l| *l != id);
        self.ops.lock().retain(|op| op.id != id);
        self.done.lock().retain(|d| d.0 != id);
    }
    fn end(&self, id: u64, status: u32, len: usize) {
        let mut live = self.live.lock();
        if let Some(i) = live.iter().position(|l| *l == id) {
            live.swap_remove(i);
            self.done.lock().push_back((id, status, len));
            drop(live);
            self.domain.line.wake();
        }
    }
    /// Take back what waits at an endpoint. Its requests end as cancelled.
    pub(super) fn abort(&self, endpoint: u8) {
        let mut stopped = Vec::new();
        self.ops.lock().retain(|op| {
            let hit = matches!(op.what, What::Transfer(ep) if ep == endpoint);
            if hit {
                stopped.push(op.id);
            }
            !hit
        });
        for id in stopped {
            self.end(id, CANCELLED, 0);
        }
    }
    pub(super) fn finished(&self) -> Option<(u64, u32, usize)> {
        self.done.lock().pop_front()
    }
    pub(super) fn answer(&self, id: u64, status: u32) {
        self.results.lock().push((id, status));
    }
    pub(super) fn cancel(&self, id: u64) {
        let queued = {
            let mut ops = self.ops.lock();
            let index = ops.iter().position(|op| op.id == id);
            index.and_then(|i| ops.remove(i)).is_some()
        };
        if queued {
            self.end(id, CANCELLED, 0);
        }
    }
    pub(super) fn result(&self, id: u64) -> Option<u32> {
        let mut all = self.results.lock();
        let index = all.iter().position(|r| r.0 == id)?;
        Some(all.swap_remove(index).1)
    }
    unsafe fn control(&self, setup: [u8; 8], data: u64, len: usize) -> Result<usize, &'static str> {
        let word = |i: usize| u16::from_le_bytes([setup[i], setup[i + 1]]);
        let packet = SetupPacket {
            bm_request_type: setup[0],
            b_request: setup[1],
            w_value: word(2),
            w_index: word(4),
            w_length: len as u16,
        };
        let a = self.device.address;
        if setup[0] & 0x80 != 0 {
            let speed = self.device.speed;
            let got = xhci::hid_control_transfer(a, speed, 0, &packet, true, len as u16)?;
            let n = got.len().min(len);
            (data as *mut u8).copy_from_nonoverlapping(got.as_ptr(), n);
            Ok(n)
        } else if len == 0 {
            xhci::hid_control_transfer(a, self.device.speed, 0, &packet, false, 0).map(|_| 0)
        } else {
            let bytes = core::slice::from_raw_parts(data as *const u8, len);
            xhci::class_control_out(a, &packet, bytes).map(|_| len)
        }
    }
}
/// Runs transfers one after another. Input endpoints are asked every
/// millisecond while somebody waits for them.
extern "C" fn engine() {
    let own = STARTS.lock().pop();
    if let Some(e) = own {
        // What a longer transfer brought in excess of the request
        let mut rest: Vec<(u8, Vec<u8>)> = Vec::new();
        let page = Run::new(PIECE);
        while !e.domain.dead() {
            let mut busy = false;
            let next = {
                let mut ops = e.ops.lock();
                let output = |op: &Op| !matches!(op.what, What::Transfer(ep) if ep & 0x80 != 0);
                ops.iter().position(output).and_then(|i| ops.remove(i))
            };
            if let Some(op) = next {
                busy = true;
                let result = unsafe { output(e, &op, page.as_ref()) };
                if let Err(why) = result {
                    crate::serial_println!("NT driver: USB transfer failed: {}", why);
                }
                e.end(op.id, if result.is_ok() { 0 } else { FAILED }, result.unwrap_or(0));
            }
            let mut asked = 0u32;
            for i in 0.. {
                let Some((id, ep, data, len)) = e.ops.lock().get(i).and_then(|op| match op.what {
                    What::Transfer(ep) if ep & 0x80 != 0 => Some((op.id, ep, op.data, op.len)),
                    _ => Some((0, 0, 0, 0)),
                }) else {
                    break;
                };
                if ep == 0 || asked & 1 << (ep & 15) != 0 {
                    continue;
                }
                asked |= 1 << (ep & 15);
                let mut buf = [0u8; 4096];
                let kept = rest.iter().position(|(at, _)| *at == ep).map(|i| rest.swap_remove(i).1);
                let got = match kept {
                    Some(bytes) => Ok(Some(bytes)),
                    None => xhci::poll_once(e.device.address, ep, len.min(4096), &mut buf)
                        .map(|n| n.map(|n| buf[..n].to_vec())),
                };
                match got {
                    Ok(None) => continue,
                    Ok(Some(mut bytes)) => {
                        let n = bytes.len().min(len);
                        // Look again: nobody may write into memory given back.
                        let mut ops = e.ops.lock();
                        let Some(at) = ops.iter().position(|op| op.id == id) else {
                            drop(ops);
                            rest.push((ep, bytes));
                            break;
                        };
                        unsafe { (data as *mut u8).copy_from_nonoverlapping(bytes.as_ptr(), n) };
                        ops.remove(at);
                        drop(ops);
                        if bytes.len() > n {
                            rest.push((ep, bytes.split_off(n)));
                        }
                        e.end(id, 0, n);
                    }
                    Err(why) => {
                        crate::serial_println!("NT driver: USB input failed: {}", why);
                        e.ops.lock().retain(|op| op.id != id);
                        e.end(id, FAILED, 0);
                    }
                }
                busy = true;
                break;
            }
            if !busy {
                context::pause(1);
            }
        }
    }
    scheduler::exit_current(0);
}
unsafe fn output(e: &Engine, op: &Op, page: Option<&Run>) -> Result<usize, &'static str> {
    match op.what {
        What::Nothing => Ok(0),
        What::Control(setup) if op.len <= 4096 => e.control(setup, op.data, op.len),
        What::Transfer(ep) if op.len <= MOST => {
            let page = page.ok_or("not enough memory")?;
            let mut all = e.device.interfaces.iter().flat_map(|i| &i.endpoints);
            if !all.any(|x| x.address == ep) {
                return Err("unknown endpoint");
            }
            // Full pieces end with a full packet, so the device sees one transfer.
            let mut sent = 0;
            loop {
                let len = (op.len - sent).min(PIECE);
                page.ptr.copy_from_nonoverlapping((op.data as *const u8).add(sent), len);
                let done =
                    xhci::patient_transfer(e.device.address, ep, page.physical(), len, 5000)?;
                sent += done;
                if done < len || sent == op.len {
                    return Ok(sent);
                }
            }
        }
        _ => Err("transfer is too long"),
    }
}

// ---- life of a device --------------------------------------------------------------------------
pub(super) fn claim(p: &PciDevice) {
    CLAIMED.lock().push(p.device);
}
/// The driver is gone. The Bluetooth stack talks to the device itself.
pub(super) fn release(p: &PciDevice) {
    ENGINES.lock().retain(|e| e.device.address != p.device);
    CLAIMED.lock().retain(|a| *a != p.device);
    crate::drivers::bluetooth::usb_transport::restart(p.device);
}
pub(super) fn attach(p: &PciDevice, domain: &'static Domain) -> Option<&'static Engine> {
    let device = usb::devices().into_iter().find(|d| d.address == p.device && suitable(d))?;
    let engine: &'static Engine = Box::leak(Box::new(Engine {
        device,
        domain,
        ops: Spinlock::new(VecDeque::new()),
        live: Spinlock::new(Vec::new()),
        done: Spinlock::new(VecDeque::new()),
        jobs: Spinlock::new(VecDeque::new()),
        results: Spinlock::new(Vec::new()),
        inputs: Spinlock::new(Vec::new()),
        command: Spinlock::new(None),
        output: Spinlock::new(None),
        ready: AtomicBool::new(false),
    }));
    STARTS.lock().push(engine);
    if scheduler::spawn_worker(self::engine, context::DRIVERS, "nt_usb") == 0 {
        STARTS.lock().retain(|e| !core::ptr::eq(*e, engine));
        return None;
    }
    ENGINES.lock().push(engine);
    Some(engine)
}
/// What Windows asks a new adapter before anything else. The driver loads the
/// firmware while the configuration is selected.
pub(super) fn bring_up(h: &'static Host, e: &'static Engine) -> Result<(), String> {
    let run = |urb: u64, what: &str| -> Result<(), String> {
        let id = e.send(urb);
        let mut status = None;
        let mut poll = |ms| {
            context::wait(Some(ms), || {
                status = e.result(id);
                status.is_some()
            });
            status
        };
        // The firmware takes a few seconds. A longer wait shows in the log.
        let status = poll(10_000).or_else(|| {
            crate::serial_println!("NT driver: {} takes long", what);
            poll(50_000)
        });
        match status {
            Some(s) if (s as i32) >= 0 => Ok(()),
            Some(s) => Err(alloc::format!("{} failed with {:#x}", what, s)),
            None => Err(alloc::format!("{} got no answer", what)),
        }
    };
    let urb = memory::allocate(0x1000);
    if urb.is_null() {
        return Err("not enough memory".into());
    }
    let data = urb as u64 + 0x800;
    unsafe {
        let descriptor = |kind: u8, len: u32| {
            urb.write_bytes(0, 0x100);
            set(urb, 0, 0x88u16);
            set(urb, 2, DESCRIPTOR);
            set(urb, 0x20, 1u32);
            set(urb, 0x24, len);
            set(urb, 0x28, data);
            set(urb, 0x83, kind);
        };
        descriptor(1, 18);
        run(urb as u64, "reading the device descriptor")?;
        let config = e.device.config_raw.len().min(0x700);
        descriptor(2, config as u32);
        run(urb as u64, "reading the configuration")?;
        urb.write_bytes(0, 0x700);
        set(urb, 2, SELECT);
        set(urb, 0x18, data);
        let mut at = 0x28;
        for i in e.device.interfaces.iter().filter(|i| i.alternate == 0) {
            let bytes = 0x18 + 0x18 * i.endpoints.len();
            if at + bytes > 0x700 {
                break;
            }
            set(urb, at, bytes as u16);
            set(urb, at + 2, i.number);
            set(urb, at + 0x10, i.endpoints.len() as u32);
            for n in 0..i.endpoints.len() {
                set(urb, at + 0x18 + n * 0x18 + 0x10, 4096u32);
            }
            at += bytes;
        }
        set(urb, 0, at as u16);
        run(urb as u64, "selecting the configuration")?;
    }
    if h.domain.dead() {
        return Err("device stopped".into());
    }
    e.ready.store(true, Ordering::Release);
    crate::serial_println!("NT driver: USB adapter ready");
    crate::drivers::bluetooth::usb_transport::restart(e.device.address);
    Ok(())
}

// ---- for the Bluetooth stack ----------------------------------------------------------------------
impl Engine {
    fn send(&self, urb: u64) -> u64 {
        let id = number();
        self.jobs.lock().push_back((id, urb));
        self.domain.line.wake();
        id
    }
    fn transfer(&self, endpoint: u8, len: usize) -> Option<u64> {
        let urb = memory::allocate(0x100 + len);
        if urb.is_null() {
            return None;
        }
        unsafe {
            urb.write_bytes(0, 0x100);
            set(urb, 0, 0x80u16);
            set(urb, 2, TRANSFER);
            set(urb, 0x18, pipe_handle(endpoint));
            set(urb, 0x20, if endpoint & 0x80 != 0 { 3u32 } else { 0 });
            set(urb, 0x24, len as u32);
            set(urb, 0x28, urb as u64 + 0x100);
        }
        Some(urb as u64)
    }
}
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum State {
    /// The Bluetooth stack uses the device directly.
    None,
    Starting,
    Ready,
}
fn find(address: u8) -> Option<&'static Engine> {
    ENGINES.lock().iter().copied().find(|e| e.device.address == address)
}
pub(crate) fn state(address: u8) -> State {
    match find(address) {
        Some(e) if e.domain.dead() => State::Starting,
        Some(e) if e.ready.load(Ordering::Acquire) => State::Ready,
        Some(_) => State::Starting,
        None if CLAIMED.lock().contains(&address) => State::Starting,
        None => State::None,
    }
}
/// A Windows driver has the device, or it is not yet known whether one will.
pub(crate) fn wanted(address: u8) -> bool {
    LOOKING.load(Ordering::Acquire) != 0 || state(address) != State::None
}
type Answer<T> = Result<T, &'static str>;
/// Requests for input that wait at the same time. Windows keeps several, and
/// the Realtek driver loads its firmware when it sees the third one.
const WAITING: usize = 4;
/// Room for a whole event, and for a data packet
const EVENT: usize = 264;
const PACKET: usize = 1024;
/// Bytes that arrived, or zero. More requests wait already.
pub(crate) fn poll_in(address: u8, endpoint: u8, buf: &mut [u8]) -> Answer<usize> {
    let e = find(address).ok_or("driver is gone")?;
    let mut inputs = e.inputs.lock();
    let mut n = 0;
    // The driver answers them in their order.
    if let Some(i) = inputs.iter().position(|(ep, _, _)| *ep == endpoint) {
        let (_, id, urb) = inputs[i];
        if let Some(status) = e.result(id) {
            inputs.remove(i);
            unsafe {
                n = (field::<u32>(urb as *const u8, 0x24) as usize).min(buf.len());
                buf.as_mut_ptr().copy_from_nonoverlapping((urb as *const u8).add(0x100), n);
                memory::free(urb as *mut u8);
            }
            if (status as i32) < 0 {
                return Err("input through the driver failed");
            }
        }
    }
    let all = e.device.interfaces.iter().flat_map(|i| &i.endpoints);
    let event = all.clone().any(|x| x.address == endpoint && x.attributes & 3 == 3);
    while inputs.iter().filter(|(ep, _, _)| *ep == endpoint).count() < WAITING {
        let len = if event { EVENT } else { PACKET };
        let urb = e.transfer(endpoint, len).ok_or("not enough memory")?;
        inputs.push((endpoint, e.send(urb), urb));
    }
    Ok(n)
}
fn wait(e: &Engine, id: u64, urb: u64) -> Answer<()> {
    for _ in 0..1000 {
        if let Some(status) = e.result(id) {
            unsafe { memory::free(urb as *mut u8) };
            return if (status as i32) >= 0 { Ok(()) } else { Err("driver refused a request") };
        }
        if e.domain.dead() {
            break;
        }
        context::pause(1);
    }
    // The memory stays: the driver may still use it.
    Err("no answer from the driver")
}
/// Returns at once. The driver may keep the first command for seconds, until
/// the firmware runs, and the caller serves the keyboard as well.
pub(crate) fn control_out(address: u8, setup: &SetupPacket, data: &[u8]) -> Answer<()> {
    let e = find(address).ok_or("driver is gone")?;
    let before = e.command.lock().take();
    if let Some((id, urb)) = before {
        wait(e, id, urb)?;
    }
    let urb = memory::allocate(0x100 + data.len());
    if urb.is_null() {
        return Err("not enough memory");
    }
    unsafe {
        urb.write_bytes(0, 0x100);
        urb.add(0x100).copy_from_nonoverlapping(data.as_ptr(), data.len());
        set(urb, 0, 0x88u16);
        let whole = setup.bm_request_type & 3 == 0;
        set(urb, 2, if whole { CLASS_DEVICE } else { CLASS_INTERFACE });
        set(urb, 0x24, data.len() as u32);
        set(urb, 0x28, urb as u64 + 0x100);
        set(urb, 0x81, setup.b_request);
        set(urb, 0x82, setup.w_value);
        set(urb, 0x84, setup.w_index);
    }
    *e.command.lock() = Some((e.send(urb as u64), urb as u64));
    Ok(())
}
pub(crate) fn bulk_out(address: u8, endpoint: u8, data: &[u8]) -> Answer<()> {
    let e = find(address).ok_or("driver is gone")?;
    let before = e.output.lock().take();
    if let Some((id, urb)) = before {
        wait(e, id, urb)?;
    }
    let urb = e.transfer(endpoint, data.len()).ok_or("not enough memory")?;
    unsafe { (urb as *mut u8).add(0x100).copy_from_nonoverlapping(data.as_ptr(), data.len()) };
    *e.output.lock() = Some((e.send(urb), urb));
    Ok(())
}
/// Searches for a package that have not ended
static LOOKING: AtomicU32 = AtomicU32::new(0);
/// A device was plugged in. Called with the controller locked, so the work
/// happens on another thread.
pub(crate) fn arrived(dev: &UsbDevice) {
    if suitable(dev) {
        LOOKING.fetch_add(1, Ordering::AcqRel);
        if scheduler::spawn_worker(look, context::DRIVERS, "nt_usb_new") == 0 {
            LOOKING.fetch_sub(1, Ordering::AcqRel);
        }
    }
}
extern "C" fn look() {
    for p in devices() {
        if find(p.device).is_none() && !CLAIMED.lock().contains(&p.device) {
            super::plugged(&p);
        }
    }
    LOOKING.fetch_sub(1, Ordering::AcqRel);
    scheduler::exit_current(0);
}
pub(crate) fn gone(dev: &UsbDevice) {
    if let Some(e) = find(dev.address) {
        e.domain.stop();
    }
}
pub(super) const fn cancelled() -> u32 {
    CANCELLED
}
