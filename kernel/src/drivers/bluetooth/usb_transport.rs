//! One USB HCI adapter. Enumeration can hold the controller lock. It only
//! publishes the device. All transfers run later on the USB poll thread.

use super::{
    hci::{Controller, State},
    BdAddr,
};
use crate::arch::x86::pit::{get_ticks, TICK_HZ};
use crate::drivers::usb::{
    uhci, xhci, ControllerType, SetupPacket, UsbDevice, UsbEndpoint, UsbInterface, UsbSpeed,
};
use crate::sync::spinlock::Spinlock;

#[path = "../../../../drivers/usb/bluetooth/output.rs"]
mod output;
#[path = "../../../../drivers/usb/bluetooth/endpoints.rs"]
mod endpoints;

struct Adapter {
    acl_in: u8,
    acl_out: u8,
    keys: crate::drivers::usb::hid::ExternalKeyboard,
    buttons: u8,
    input_active: bool,
    host: ControllerType,
    started: bool,
    /// End of the time in which a driver may load the firmware
    patience: Option<u32>,
    port: u8,
    address: u8,
    interface: u8,
    max_packet: u16,
    events: UsbEndpoint,
    pipes: Option<uhci::Pipes>,
    toggle: u8,
    command_active: bool,
    hci: Controller,
}

/// Way to an adapter: through its Windows driver if it has one
mod link {
    use crate::drivers::{
        nt::usb::{self as driver, State},
        usb::{xhci, SetupPacket},
    };
    type Result<T> = core::result::Result<T, &'static str>;
    pub(super) fn driven(addr: u8) -> bool {
        driver::state(addr) != State::None
    }
    pub(super) fn poll_in(addr: u8, ep: u8, buf: &mut [u8]) -> Result<usize> {
        match driver::state(addr) {
            State::None => xhci::poll_in(addr, ep, buf),
            _ => driver::poll_in(addr, ep, buf),
        }
    }
    /// The next packet of an event, or a whole one through a driver
    pub(super) fn event(addr: u8, ep: super::UsbEndpoint, buf: &mut [u8]) -> Result<usize> {
        match driver::state(addr) {
            State::None => xhci::poll_in(addr, ep.address, &mut buf[..ep.max_packet_size as usize]),
            _ => driver::poll_in(addr, ep.address, buf),
        }
    }
    pub(super) fn control_out(addr: u8, setup: &SetupPacket, data: &[u8]) -> Result<()> {
        match driver::state(addr) {
            State::None => xhci::class_control_out(addr, setup, data),
            _ => driver::control_out(addr, setup, data),
        }
    }
    pub(super) fn bulk_out(addr: u8, ep: u8, data: &[u8]) -> Result<()> {
        match driver::state(addr) {
            State::None => xhci::class_bulk_out(addr, ep, data),
            _ => driver::bulk_out(addr, ep, data),
        }
    }
}
/// Another way to the adapter: begin with a reset of it.
pub(crate) fn restart(address: u8) {
    if let Some(a) = ADAPTER.lock().as_mut().filter(|a| a.address == address) {
        a.release();
        a.started = false;
        a.hci = Controller::new(get_ticks());
    }
}

static ADAPTER: Spinlock<Option<Adapter>> = Spinlock::new(None);

pub fn status() -> (State, Option<BdAddr>) {
    ADAPTER
        .lock()
        .as_ref()
        .map(|a| (a.hci.state, a.hci.addr))
        .unwrap_or((State::Detached, None))
}

pub(super) fn inquiry(cancel: bool) -> bool {
    ADAPTER
        .lock()
        .as_mut()
        .is_some_and(|a| a.hci.inquiry(cancel, get_ticks()))
}

/// Only the initiating device-capable task can view or answer its prompt.
/// A reply must identify the exact peer, phase and displayed passkey.
pub fn pairing(owner: u32, op: u32, msg: [u8; 12], manager: bool) -> Option<[u8; 12]> {
    let now = get_ticks();
    let mut slot = ADAPTER.lock();
    let a = slot.as_mut()?;
    let hci = &mut a.hci;
    if op == 0x704 {
        let peer = BdAddr(msg[1..7].try_into().ok()?);
        let list = super::DISCOVERED.lock();
        let class = list.iter().find(|d| d.addr == peer)?.class_of_device;
        // Only offer Just Works for audio devices and pointing-only peripherals.
        let allow = matches!((class >> 8) & 31, 4) || (class & 0x1fc0) == 0x0580;
        if !hci.pair(owner, peer, now, allow) {
            return None;
        }
        hci.session.as_mut()?.bonding =
            manager && a.host == ControllerType::Xhci && matches!((class >> 8) & 31, 4 | 5);
        if a.host == ControllerType::Xhci && (class >> 8) & 31 == 4 {
            hci.session.as_mut()?.input_kind = super::hci::ssp::acl::AUDIO;
        } else if a.host == ControllerType::Xhci && (class >> 8) & 31 == 5 {
            hci.session.as_mut()?.input_kind = ((class >> 6) & 3) as u8;
        }
    }
    let session = hci.session.as_mut()?;
    let snapshot = session.snapshot(owner)?;
    match op {
        0x704 | 0x705 => {}
        0x706 | 0x707 if snapshot == msg && session.decide(op == 0x706, now) => {}
        0x708 if snapshot == msg => {
            if session.failed() {
                hci.session = None;
            } else {
                session.close(now);
            }
        }
        _ => return None,
    }
    Some(snapshot)
}

pub fn probe(dev: &UsbDevice, iface: &UsbInterface) -> bool {
    if (iface.class, iface.subclass, iface.protocol) != (0xE0, 1, 1) {
        return false;
    }
    if !matches!(
        (dev.controller, dev.speed),
        (ControllerType::Uhci, UsbSpeed::Full)
            | (ControllerType::Xhci, UsbSpeed::Full | UsbSpeed::High)
    ) {
        crate::serial_println!("[BT] USB controller lacks HCI event support");
        return false;
    }
    if !(1..=127).contains(&dev.address) || !matches!(dev.max_packet_size, 8 | 16 | 32 | 64) {
        return false;
    }
    let Some((events, acl_in, acl_out)) = endpoints::hci(iface, dev.speed) else {
        // SCO-only companion interfaces are handled after HCI probing.
        if iface.endpoints.iter().any(|e| matches!(e.attributes & 3, 2 | 3)) {
            crate::serial_println!(
                "[BT] {:04x}:{:04x} interface {} unsupported HCI endpoints",
                dev.vendor_id, dev.product_id, iface.number
            );
        }
        return false;
    };
    let mut slot = ADAPTER.lock();
    if slot.is_some() {
        return false;
    }
    *slot = Some(Adapter {
        acl_in,
        acl_out,
        keys: Default::default(),
        buttons: 0,
        input_active: false,
        host: dev.controller,
        started: false,
        patience: None,
        port: dev.port,
        address: dev.address,
        interface: iface.number,
        max_packet: dev.max_packet_size,
        events,
        pipes: None,
        toggle: 0,
        command_active: false,
        hci: Controller::new(get_ticks()),
    });
    crate::serial_println!(
        "[BT] USB HCI attached, addr={} ep={:#04x} {:04x}:{:04x} if={} mps={}",
        dev.address, events.address, dev.vendor_id, dev.product_id, iface.number, events.max_packet_size
    );
    true
}

/// A Bluetooth USB function may have a second interface carrying synchronous
/// voice packets (SCO) via isochronous endpoints. HCI event and ACL transfers
/// use the primary interface. Leave the voice interface at its idle default
/// alternate while SCO audio is unsupported.
pub fn idle_sco_companion(dev: &UsbDevice, iface: &UsbInterface) -> bool {
    if iface.alternate != 0
        || (iface.class, iface.subclass, iface.protocol) != (0xe0, 1, 1)
        || !(iface.endpoints.is_empty() || sco_endpoints(iface, false))
    {
        return false;
    }
    let adapter = ADAPTER.lock();
    let Some(adapter) = adapter.as_ref() else {
        return false;
    };
    if adapter.host != dev.controller
        || adapter.port != dev.port
        || adapter.address != dev.address
        || adapter.interface.checked_add(1) != Some(iface.number)
    {
        return false;
    }
    // Require an actual SCO alternate with isochronous endpoints in both
    // directions. Reject an unrelated interface with the same USB class.
    dev.interfaces.iter().any(|alt| {
        alt.number == iface.number
            && alt.alternate != 0
            && (alt.class, alt.subclass, alt.protocol) == (0xe0, 1, 1)
            && sco_endpoints(alt, true)
    })
}

fn sco_endpoints(iface: &UsbInterface, active: bool) -> bool {
    iface.endpoints.len() == 2
        && iface.endpoints.iter().all(|ep| {
            ep.attributes & 3 == 1
                && ep.address & 0x70 == 0
                && ep.address & 15 != 0
                && (ep.max_packet_size != 0) == active
                && ep.interval != 0
        })
        && (iface.endpoints[0].address ^ iface.endpoints[1].address) & 0x80 != 0
}

pub fn disconnect(dev: &UsbDevice) {
    let mut slot = ADAPTER.lock();
    if let Some(adapter) = slot.as_mut() {
        if adapter.host != dev.controller
            || adapter.port != dev.port
            || adapter.address != dev.address
        {
            return;
        }
        if let Some(pipes) = &adapter.pipes {
            pipes.stop();
        }
        adapter.release();
        *slot = None;
        super::clear_discovered();
        crate::serial_println!("[BT] USB HCI detached");
    }
}

pub fn bond(owner: u32, restore: bool, record: &mut [u8]) -> bool {
    let mut slot = ADAPTER.lock();
    let Some(a) = slot.as_mut().filter(|a| a.host == ControllerType::Xhci) else {
        return false;
    };
    let Some(local) = a.hci.addr else {
        return false;
    };
    if record.len() != 30 {
        return false;
    }
    if !restore {
        return a
            .hci
            .session
            .as_ref()
            .is_some_and(|s| s.export(owner, local, record));
    }
    if record[..6] != local.0 || record[13] > 1 {
        return false;
    }
    let peer = BdAddr(record[6..12].try_into().unwrap());
    if !a.hci.pair(owner, peer, get_ticks(), false) {
        return false;
    }
    if !a
        .hci
        .session
        .as_mut()
        .unwrap()
        .restore(record[12], record[13] == 1, &record[14..])
    {
        a.hci.session = None;
        return false;
    }
    true
}

pub fn poll() {
    // Drop the input/audio link when the initiating desktop process exits.
    let owner = ADAPTER
        .lock()
        .as_ref()
        .and_then(|a| a.hci.session.as_ref())
        .map(|s| s.owner());
    if let Some(tid) = owner.filter(|tid| !crate::task::scheduler::thread_exists(*tid)) {
        if let Some(s) = ADAPTER
            .lock()
            .as_mut()
            .and_then(|a| a.hci.session.as_mut())
            .filter(|s| s.owner() == tid && s.snapshot(tid).is_some_and(|m| m[0] != 8))
        {
            s.close(get_ticks());
        }
    }
    poll_controller();
    // Port teardown can hold the xHCI lock. Defer route changes to this
    // worker, after both ADAPTER and all controller locks are released.
    let streaming = ADAPTER
        .lock()
        .as_ref()
        .and_then(|a| a.hci.session.as_ref())
        .and_then(|s| s.link.as_ref())
        .and_then(|l| l.audio_state())
        == Some(super::hci::ssp::avdtp::State::Active);
    if output::route(streaming).is_err() {
        if let Some(s) = ADAPTER.lock().as_mut().and_then(|a| a.hci.session.as_mut()) {
            s.close(get_ticks())
        }
    }
}
fn poll_controller() {
    if matches!(status().0, State::Detached | State::Failed) {
        return;
    }
    // Never acquire a controller lock while holding ADAPTER. Port removal
    // and hotplug enumeration already take these in the opposite order.
    let Some((host, addr, ep)) = ADAPTER
        .lock()
        .as_ref()
        .map(|a| (a.host, a.address, a.events))
    else {
        return;
    };
    // Its driver loads the firmware first.
    if crate::drivers::nt::usb::state(addr) == crate::drivers::nt::usb::State::Starting {
        return;
    }
    let result = if host == ControllerType::Xhci {
        poll_xhci(addr, ep).and_then(|_| poll_acl(addr))
    } else {
        let queues = uhci::bluetooth_pipes(addr);
        let mut slot = ADAPTER.lock();
        let Some(adapter) = slot.as_mut() else { return };
        adapter.step(queues, get_ticks())
    };
    if let Err(reason) = result {
        let mut slot = ADAPTER.lock();
        let Some(adapter) = slot
            .as_mut()
            .filter(|a| a.address == addr && a.host == host)
        else {
            return;
        };
        adapter.release();
        adapter.hci.session = None;
        if let Some(pipes) = adapter.pipes.take() {
            pipes.stop();
        }
        let stage = adapter.hci.state;
        adapter.hci.state = State::Failed;
        adapter.hci.addr = None;
        super::clear_discovered();
        crate::serial_println!("[BT] USB HCI stopped: {} (stage {:?})", reason, stage);
    }
}

// The USB poll thread serializes port removal with these transfers.
// Release ADAPTER before acquiring the xHCI controller or waiting on EP0.
fn poll_xhci(addr: u8, ep: UsbEndpoint) -> Result<(), &'static str> {
    let mut event = [0; 1024];
    let n = link::event(addr, ep, &mut event)?;
    let mut command = [0; 25];
    let setup = {
        let mut slot = ADAPTER.lock();
        let Some(a) = slot
            .as_mut()
            .filter(|a| a.host == ControllerType::Xhci && a.address == addr)
        else {
            return Ok(());
        };
        let now = get_ticks();
        if !a.started {
            a.hci = Controller::new(now);
            a.started = true;
            a.patience = link::driven(addr).then(|| now.wrapping_add(30 * TICK_HZ));
        }
        a.hci.receive(&event[..n], now)?;
        a.check_deadlines(now)?;
        let Some(bytes) = a.hci.command() else {
            return Ok(());
        };
        command
            .get_mut(..bytes.len())
            .ok_or("command too long")?
            .copy_from_slice(bytes);
        SetupPacket {
            bm_request_type: if a.interface == 0 { 0x20 } else { 0x21 },
            b_request: 0,
            w_value: 0,
            w_index: a.interface as u16,
            w_length: bytes.len() as u16,
        }
    };
    let n = setup.w_length as usize;
    let result = link::control_out(addr, &setup, &command[..n]);
    for byte in &mut command {
        unsafe { core::ptr::write_volatile(byte, 0) }
    }
    result
}

fn poll_acl(addr: u8) -> Result<(), &'static str> {
    use super::hci::ssp::acl::Input;
    use crate::drivers::usb::hid;
    let (rx, tx) = {
        let mut slot = ADAPTER.lock();
        let Some(a) = slot.as_mut() else {
            return Ok(());
        };
        if a.hci
            .session
            .as_ref()
            .and_then(|s| s.link.as_ref())
            .is_none()
        {
            if a.buttons != 0 || a.input_active {
                a.release()
            }
            return Ok(());
        }
        (a.acl_in, a.acl_out)
    };
    let mut buf = [0; 1024];
    let n = link::poll_in(addr, rx, &mut buf)?;
    let outgoing = {
        let mut slot = ADAPTER.lock();
        let Some(a) = slot.as_mut() else {
            return Ok(());
        };
        let Some(s) = a.hci.session.as_mut() else {
            return Ok(());
        };
        let Some(link) = s.link.as_mut() else {
            return Ok(());
        };
        if n > 0 {
            match link.receive(&buf[..n]) {
                Ok(Some(Input::Keys(k))) => {
                    a.input_active = true;
                    hid::external_keyboard(&mut a.keys, &k)
                }
                Ok(Some(Input::Mouse(x, y, z, b))) => {
                    crate::drivers::input::mouse::inject_relative(x, y, z, b, &mut a.buttons)
                }
                Ok(None) => {}
                Err(()) => {
                    s.close(get_ticks());
                    a.release();
                    return Ok(());
                }
            }
        }
        let cmd = link.next();
        let media = if cmd.is_none() && output::pending() {
            link.media(get_ticks())
        } else {
            None
        };
        (cmd, media)
    };
    if let (Some(pkt), _) = outgoing {
        link::bulk_out(addr, tx, &pkt[..4 + pkt[2] as usize])?
    } else if let (_, Some((handle, cid))) = outgoing {
        let mut packet = [0; super::hci::ssp::avdtp::MTU + 8];
        let n = output::send(handle, cid, &mut packet)?;
        if n != 0 {
            link::bulk_out(addr, tx, &packet[..n])?
        } else if let Some(link) = ADAPTER
            .lock()
            .as_mut()
            .and_then(|a| a.hci.session.as_mut())
            .and_then(|s| s.link.as_mut())
        {
            link.completed(handle);
        }
    }
    Ok(())
}

impl Adapter {
    fn release(&mut self) {
        if self.input_active {
            crate::drivers::usb::hid::external_keyboard(&mut self.keys, &[0; 8]);
            self.input_active = false;
        }
        if self.buttons != 0 {
            crate::drivers::input::mouse::inject_relative(0, 0, 0, 0, &mut self.buttons);
        }
    }

    fn check_deadlines(&mut self, now: u32) -> Result<(), &'static str> {
        if let Some(session) = self.hci.session.as_mut() {
            if session.expired(now, TICK_HZ) || session.failed() {
                // Reset also cancels a pending connection without a handle.
                self.hci = Controller::new(now);
                self.hci.addr = None;
                // Keep the last inquiry on a logical disconnect. The user
                // can select another peer immediately. A new search, port
                // removal or transport failure clears the discovery cache.
            }
        }
        if self.hci.state == State::Ready {
            self.patience = None;
        }
        let waits = self.patience.is_some_and(|end| (end.wrapping_sub(now) as i32) > 0);
        if !waits && self.hci.expired(now, TICK_HZ) {
            return Err("timeout");
        }
        Ok(())
    }

    fn step(&mut self, queues: Option<uhci::Pipes>, now: u32) -> Result<(), &'static str> {
        if self.pipes.is_none() {
            if let Some(pipes) = queues {
                // Enumeration can finish well before the USB thread starts.
                // Start the HCI response deadline at first dispatch.
                self.hci = Controller::new(now);
                pipes.listen(
                    self.address,
                    self.events.address,
                    self.toggle,
                    self.events.max_packet_size,
                );
                self.pipes = Some(pipes);
            } else if self.hci.expired(now, TICK_HZ) {
                return Err("controller unavailable");
            } else {
                return Ok(());
            }
        }
        let pipes = self.pipes.as_mut().unwrap();
        if self.command_active && pipes.command_done()? {
            self.command_active = false;
        }
        // A command may have been accepted by the controller before its
        // USB status stage has completed. Check both before issuing another.
        if !self.command_active {
            let mut packet = [0; 64];
            if let Some(n) = pipes.event(&mut packet[..self.events.max_packet_size as usize])? {
                self.toggle ^= 1;
                self.hci.receive(&packet[..n], now)?;
                pipes.listen(
                    self.address,
                    self.events.address,
                    self.toggle,
                    self.events.max_packet_size,
                );
            }
        }
        self.check_deadlines(now)?;
        if !self.command_active {
            if let Some(bytes) = self.hci.command() {
                let setup = SetupPacket {
                    bm_request_type: if self.interface == 0 { 0x20 } else { 0x21 },
                    b_request: 0,
                    w_value: 0,
                    w_index: self.interface as u16,
                    w_length: bytes.len() as u16,
                };
                self.pipes
                    .as_mut()
                    .unwrap()
                    .command(self.address, self.max_packet, setup, bytes);
                self.command_active = true;
            }
        }
        Ok(())
    }
}

/// No ACL endpoint scheduling yet. Do not claim successful transmission.
pub fn send_acl(_data: &[u8]) -> Result<(), &'static str> {
    Err("Bluetooth ACL transport unavailable")
}
