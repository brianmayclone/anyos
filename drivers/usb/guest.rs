// SPDX-License-Identifier: MIT
//! USB devices for virtual machines, see `docs/avm/usb.md`.
//!
//! A machine asks for one device, and the person at the desktop decides. The
//! answer holds for exactly this device and this machine, until the device is
//! pulled out or the machine ends. A device goes over as a whole.
//!
//! The USB worker does everything that takes a device from the system or gives
//! it back. Calls of programs only note what is wanted. No lock of this module
//! is held while a controller works.
use super::{class::Class, xhci::lent, xhci::renew, ControllerType, UsbDevice, UsbEndpoint, UsbSpeed};
use crate::arch::x86::pit::get_ticks;
use crate::drivers::storage::blockdev;
use crate::sync::spinlock::Spinlock;
use crate::syscall::handlers::helpers::{copy_to_user_bytes, copy_user_bytes};
use crate::task::scheduler;
use alloc::{string::String, vec::Vec};

/// Devices that are lent or asked for at the same time
const MOST: usize = 8;
/// Milliseconds for an answer of the person at the desktop
const PATIENCE: u32 = 60_000;
/// Milliseconds for a request to endpoint 0. Others may wait for as long as
/// they want, as a mouse has nothing to say while it lies still.
const CONTROL_TIME: u32 = 5_000;
/// Milliseconds after a no in which nobody may ask for the same device
const QUIET: u32 = 10_000;
/// Makers of fingerprint readers, which have no class of their own: Validity,
/// Synaptics, Goodix, Elan, AuthenTec, UPEK, EgisTec and FPC
const FINGERPRINT: [u16; 8] = [0x138a, 0x06cb, 0x27c6, 0x04f3, 0x08ff, 0x147e, 0x1c7a, 0x10a5];
const NAME: usize = 48;
const ENTRY: usize = 64;

const GONE: u32 = u32::MAX;
const WAITING: u32 = u32::MAX - 1;
const REFUSED: u32 = u32::MAX - 2;
const FAILED: u32 = u32::MAX - 3;
const NOTHING: u32 = u32::MAX - 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    Asked,
    Allowed,
    /// The worker is busy with it.
    Moving,
    Lent,
    Reset,
    Return,
}

struct Session {
    token: u32,
    owner: u32,
    machine: [u8; 32],
    user: u32,
    /// Address and attachment when it was asked for
    wanted: lent::Handle,
    device: UsbDevice,
    name: String,
    state: State,
    /// The worker has the device in its hands, whatever happens to `state`.
    busy: bool,
    asked: u32,
    handle: Option<lent::Handle>,
    /// Setting of each interface that is not in its first one
    settings: Vec<(u8, u8)>,
    configured: bool,
    control_since: Option<u32>,
}

/// The person at the desktop said no.
struct Refusal {
    owner: u32,
    wanted: lent::Handle,
    since: u32,
}

struct Lending {
    next: u32,
    sessions: Vec<Session>,
    /// Stays until the device is plugged in anew or the machine ends.
    refusals: Vec<Refusal>,
    /// Name of a device that has to be plugged in anew
    lost: Option<String>,
    names: Vec<(lent::Handle, String)>,
    /// Somebody looks at the list, and names are missing.
    nameless: bool,
}

static LENDING: Spinlock<Lending> = Spinlock::new(Lending {
    next: 1,
    sessions: Vec::new(),
    refusals: Vec::new(),
    lost: None,
    names: Vec::new(),
    nameless: false,
});

fn change<R>(token: u32, f: impl FnOnce(&mut Session) -> R) -> Option<R> {
    LENDING.lock().sessions.iter_mut().find(|s| s.token == token).map(f)
}

/// Whether a device may go to a machine at all. Not what the system itself
/// needs, and nothing that needs fixed times, as sound and pictures do.
fn suitable(dev: &UsbDevice) -> bool {
    dev.controller == ControllerType::Xhci
        && dev.num_configs == 1
        && !dev.interfaces.is_empty()
        && !super::hid::has_keyboard(dev)
        && !super::hid::last_pointer(dev)
        && !crate::drivers::network::rtl8188eu::detected(dev)
        && !crate::drivers::nt::usb::wanted(dev.address)
        && dev.interfaces.iter().all(|i| {
            let class = Class::identify(i.class, i.subclass, i.protocol);
            let taken = matches!(
                class,
                Class::Hub | Class::Bluetooth | Class::Ethernet | Class::Ncm | Class::Rndis | Class::Audio | Class::Camera
            );
            !taken
                // Wireless adapters of all kinds, smart cards, and what proves who
                // sits at the computer
                && !matches!(i.class, 0xe0 | 0x0b)
                && !super::synaptics::matches(dev, i)
                && !(i.class == 0xff && FINGERPRINT.contains(&dev.vendor_id))
                && (i.class, i.protocol) != (3, 1)
                && !super::cdc_ecm::known_adapter(dev.vendor_id, dev.product_id, i)
                && !super::cdc_ecm::vendor_matches(dev, i)
        })
}

fn volumes(dev: &UsbDevice) -> (Vec<u8>, bool) {
    let disks = super::storage::disks(dev.port, dev.controller);
    let ids: Vec<u32> = blockdev::list_devices()
        .iter()
        .filter(|d| disks.contains(&d.disk_id))
        .map(|d| d.id as u32)
        .collect();
    let mounted = !ids.is_empty() && crate::fs::vfs::mounted(&ids);
    (disks, mounted)
}

fn kind(dev: &UsbDevice) -> &'static str {
    dev.interfaces.first().map_or("USB", |i| Class::identify(i.class, i.subclass, i.protocol).name())
}

/// A device can call itself anything, and the name stands in a question of the
/// system. So only plain characters, and not many.
fn plain(name: &str) -> String {
    let good = |c: &char| c.is_ascii_alphanumeric() || " -_.+()/".contains(*c);
    String::from(name.chars().filter(good).take(NAME - 1).collect::<String>().trim())
}

fn read_name(dev: &UsbDevice) -> String {
    let setup = super::SetupPacket {
        bm_request_type: 0x80, b_request: 6, w_value: 0x0100, w_index: 0, w_length: 18,
    };
    let string = |index: u8| {
        super::get_string_descriptor(dev.address, dev.controller, dev.speed, dev.max_packet_size, index)
            .map(|s| plain(&s))
            .unwrap_or_default()
    };
    let raw = super::hid_control_transfer(
        dev.address, dev.controller, dev.speed, dev.max_packet_size, &setup, true, 18,
    );
    match raw {
        Ok(raw) if raw.len() >= 18 && raw[15] != 0 => string(raw[15]),
        _ => String::new(),
    }
}

/// No driver of the system uses it from here on.
fn part(dev: &UsbDevice) {
    super::storage::disconnect(dev.port, dev.controller);
    super::cdc_acm::disconnect(dev.port, dev.controller);
    super::cdc_ecm::disconnect(dev.port, dev.controller);
    super::remove_device(dev.port, dev.controller);
}

/// Take a device from the system and make it new for the machine.
fn take(wanted: lent::Handle, dev: &UsbDevice) -> Option<(UsbDevice, lent::Handle)> {
    // It may have changed since the question.
    if lent::handle(dev.address) != Some(wanted) || !suitable(dev) {
        return None;
    }
    let (disks, mounted) = volumes(dev);
    if mounted {
        return None;
    }
    // A card reader has several. Look at all before the first one goes, as none
    // may stay behind signed off.
    let there: Vec<u8> = disks.into_iter().filter(|d| blockdev::find_device(*d, None).is_some()).collect();
    if there.iter().any(|d| !blockdev::is_removable(*d) || blockdev::try_modify_unmounted(*d).is_none()) {
        return None;
    }
    for (at, disk) in there.iter().enumerate() {
        // Somebody can still have begun to write in between.
        let gone = (0..20).any(|_| {
            blockdev::detach(*disk, false) || {
                crate::arch::x86::pit::delay_ms(10);
                false
            }
        });
        if !gone {
            if at > 0 {
                // Bring the others back in the same way as after a loan.
                part(dev);
                if let Some(fresh) = again(dev) {
                    super::register_device(fresh);
                }
            }
            return None;
        }
    }
    part(dev);
    let fresh = again(dev)?;
    let Some(handle) = lent::handle(fresh.address) else {
        super::register_device(fresh);
        return None;
    };
    Some((fresh, handle))
}

/// Reset it. Only the same device counts, not one that was put in its place.
fn again(dev: &UsbDevice) -> Option<UsbDevice> {
    match renew::renew(dev.address) {
        Ok(fresh) if same(&fresh, dev) => Some(fresh),
        Ok(fresh) => {
            super::register_device(fresh);
            None
        }
        Err(error) => {
            crate::serial_println!("  USB: device {} did not come back: {}", dev.address, error);
            if error == renew::EMPTY {
                return None;
            }
            let mut lending = LENDING.lock();
            let name = lending.sessions.iter().find(|s| s.device.port == dev.port).map(|s| s.name.clone());
            lending.lost = Some(name.unwrap_or_else(|| String::from(kind(dev))));
            None
        }
    }
}

fn same(a: &UsbDevice, b: &UsbDevice) -> bool {
    (a.vendor_id, a.product_id, a.device_revision) == (b.vendor_id, b.product_id, b.device_revision)
        && a.config_raw == b.config_raw
}

/// Called by the USB worker.
pub(super) fn poll() {
    let (nameless, work): (bool, Vec<_>) = {
        let mut lending = LENDING.lock();
        if lending.sessions.is_empty() && !lending.nameless {
            return;
        }
        let now = get_ticks();
        lending.sessions.retain(|s| s.state != State::Asked || now.wrapping_sub(s.asked) < PATIENCE);
        let work = lending.sessions.iter_mut()
            .filter(|s| matches!(s.state, State::Allowed | State::Reset | State::Return))
            .map(|s| {
                (s.token, begin(s), s.wanted, s.device.clone())
            })
            .collect();
        (core::mem::take(&mut lending.nameless), work)
    };
    for (token, state, wanted, dev) in work {
        let result = match state {
            State::Allowed => take(wanted, &dev),
            State::Reset => again(&dev).and_then(|d| lent::handle(d.address).map(|h| (d, h))),
            _ => {
                let fresh = again(&dev);
                LENDING.lock().sessions.retain(|s| s.token != token);
                if let Some(fresh) = fresh {
                    super::register_device(fresh);
                }
                continue;
            }
        };
        let left = finish(&mut LENDING.lock().sessions, token, result);
        if let Some(device) = left {
            super::register_device(device);
        }
    }
    if nameless {
        for dev in super::devices().iter().filter(|d| suitable(d)) {
            let Some(handle) = lent::handle(dev.address) else { continue };
            if LENDING.lock().names.iter().any(|n| n.0 == handle) {
                continue;
            }
            let name = read_name(dev);
            let mut lending = LENDING.lock();
            if lending.names.len() >= 32 {
                lending.names.remove(0);
            }
            lending.names.push((handle, name));
        }
    }
}

/// The worker starts with a device. Tells what it has to do.
fn begin(s: &mut Session) -> State {
    s.busy = true;
    core::mem::replace(&mut s.state, State::Moving)
}

/// The worker is through with a device. Without a loan that waits for it the
/// device is given back to the caller.
fn finish(
    sessions: &mut Vec<Session>, token: u32, result: Option<(UsbDevice, lent::Handle)>,
) -> Option<UsbDevice> {
    let at = sessions.iter().position(|s| s.token == token);
    let Some((device, handle)) = result else {
        if let Some(at) = at {
            sessions.remove(at);
        }
        return None;
    };
    let Some(at) = at else { return Some(device) };
    let s = &mut sessions[at];
    (s.device, s.handle, s.busy) = (device, Some(handle), false);
    s.settings.clear();
    (s.configured, s.control_since) = (true, None);
    // `Return` if the machine ended meanwhile. The next round does that.
    if s.state == State::Moving {
        s.state = State::Lent;
    }
    None
}

/// A machine has a device, which would lose its power in a deep sleep.
pub(crate) fn any_lent() -> bool {
    LENDING.lock().sessions.iter().any(|s| s.state != State::Asked)
}

/// Something was pulled out of a port.
pub(super) fn gone(port: u8, controller: ControllerType) {
    if controller != ControllerType::Xhci {
        return;
    }
    pulled(&mut LENDING.lock().sessions, port);
}

fn pulled(sessions: &mut Vec<Session>, port: u8) {
    // While the worker moves a device, it is the one that calls this.
    sessions.retain(|s| s.device.port != port || s.busy);
}

fn leave(s: &mut Session) -> bool {
    if matches!(s.state, State::Asked | State::Allowed) {
        return false;
    }
    s.state = State::Return;
    true
}

/// A thread ended, however it did. Its devices come back.
pub(crate) fn cleanup_for_thread(tid: u32) {
    let mut lending = LENDING.lock();
    lending.sessions.retain_mut(|s| s.owner != tid || leave(s));
    // The pause for everybody still holds.
    let now = get_ticks();
    lending.refusals.retain_mut(|r| {
        if r.owner == tid {
            r.owner = 0;
        }
        r.owner != 0 || now.wrapping_sub(r.since) < QUIET
    });
}

/// The name of a device that did not survive its reset, told once
pub(crate) fn lost() -> Option<[u8; NAME]> {
    let name = LENDING.lock().lost.take()?;
    let mut out = [0u8; NAME];
    out[..name.len()].copy_from_slice(name.as_bytes());
    Some(out)
}

/// The oldest open question for the monitor of the desktop: number, thread,
/// name of the program and name of the device
pub(crate) fn question(user: u32) -> Option<[u8; 88]> {
    let lending = LENDING.lock();
    let s = lending.sessions.iter().find(|s| s.state == State::Asked && s.user == user)?;
    let mut out = [0u8; 88];
    out[..4].copy_from_slice(&s.token.to_le_bytes());
    out[4..8].copy_from_slice(&s.owner.to_le_bytes());
    out[8..40].copy_from_slice(&s.machine);
    out[40..40 + s.name.len()].copy_from_slice(s.name.as_bytes());
    Some(out)
}

pub(crate) fn decide(user: u32, token: u32, allow: bool) -> bool {
    let mut lending = LENDING.lock();
    let Some(at) = (lending.sessions.iter())
        .position(|s| s.token == token && s.user == user && s.state == State::Asked)
    else {
        return false;
    };
    if allow {
        lending.sessions[at].state = State::Allowed;
    } else {
        let s = lending.sessions.remove(at);
        if lending.refusals.len() >= 32 {
            lending.refusals.remove(0);
        }
        lending.refusals.push(Refusal { owner: s.owner, wanted: s.wanted, since: get_ticks() });
    }
    true
}

/// Number of the device, maker, product, class, state (0 free, 1 a volume is
/// in use, 2 asked for, 3 lent, 4 refused), port, 1 while the name is still
/// being read, and name
fn entry(number: u64, dev: &UsbDevice, state: u8, name: &str) -> [u8; ENTRY] {
    let mut entry = [0u8; ENTRY];
    entry[..8].copy_from_slice(&number.to_le_bytes());
    entry[8..10].copy_from_slice(&dev.vendor_id.to_le_bytes());
    entry[10..12].copy_from_slice(&dev.product_id.to_le_bytes());
    entry[12] = dev.interfaces.first().map_or(0, |i| i.class);
    entry[13] = state;
    entry[14] = dev.port;
    entry[16..16 + name.len()].copy_from_slice(name.as_bytes());
    entry
}

fn list() -> Vec<u8> {
    let mut out = Vec::new();
    let mut asked = Vec::new();
    // A lent device keeps the number under which it was asked for.
    for s in LENDING.lock().sessions.iter() {
        let state = if matches!(s.state, State::Lent | State::Reset) { 3 } else { 2 };
        out.extend_from_slice(&entry(s.wanted.number(), &s.device, state, &s.name));
        asked.push(s.wanted);
    }
    for dev in super::devices().iter().filter(|d| suitable(d)).take(32) {
        let Some(handle) = lent::handle(dev.address).filter(|h| !asked.contains(h)) else { continue };
        let (known, refused) = {
            let mut lending = LENDING.lock();
            let known = lending.names.iter().find(|n| n.0 == handle).map(|n| n.1.clone());
            lending.nameless |= known.is_none();
            (known, lending.refusals.iter().any(|r| r.wanted == handle))
        };
        let unread = known.is_none();
        let name = known.filter(|n| !n.is_empty()).unwrap_or_else(|| String::from(kind(dev)));
        let state = if refused { 4 } else { volumes(dev).1 as u8 };
        let mut entry = entry(handle.number(), dev, state, &name);
        entry[15] = unread as u8;
        out.extend_from_slice(&entry);
    }
    out
}

fn ask(number: u64) -> Option<u32> {
    let user = crate::syscall::handlers::capture::watched()?;
    let found = super::devices().into_iter().find_map(|d| {
        let handle = lent::handle(d.address).filter(|h| h.number() == number)?;
        Some((d, handle))
    });
    let (device, wanted) = found.filter(|(d, _)| suitable(d))?;
    if volumes(&device).1 {
        return None;
    }
    let owner = scheduler::current_tid();
    let machine = crate::syscall::handlers::capture::asker::short();
    let mut lending = LENDING.lock();
    let open = |s: &Session| s.owner == owner && s.state == State::Asked;
    let now = get_ticks();
    let refused = |r: &Refusal| {
        r.wanted == wanted && (r.owner == owner || now.wrapping_sub(r.since) < QUIET)
    };
    if lending.refusals.iter().any(refused) {
        return None;
    }
    if lending.sessions.len() >= MOST || lending.sessions.iter().any(|s| s.wanted == wanted || open(s)) {
        return None;
    }
    let name = lending.names.iter().find(|n| n.0 == wanted).map(|n| n.1.clone()).filter(|n| !n.is_empty());
    let name = name.unwrap_or_else(|| {
        alloc::format!("{} {:04x}:{:04x}", kind(&device), device.vendor_id, device.product_id)
    });
    let token = lending.next;
    lending.next = token.checked_add(1).filter(|n| *n < NOTHING)?;
    lending.sessions.push(Session {
        token, owner, machine, user, wanted, device, name,
        state: State::Asked,
        busy: false,
        asked: get_ticks(),
        handle: None,
        settings: Vec::new(),
        configured: true,
        control_since: None,
    });
    Some(token)
}

fn endpoints(dev: &UsbDevice, interface: u8, setting: u8) -> Option<&[UsbEndpoint]> {
    (dev.interfaces.iter())
        .find(|i| (i.number, i.alternate) == (interface, setting))
        .map(|i| i.endpoints.as_slice())
}

fn setting(settings: &[(u8, u8)], interface: u8) -> u8 {
    settings.iter().find(|s| s.0 == interface).map_or(0, |s| s.1)
}

/// The endpoints in use, in the present settings
fn in_use(dev: &UsbDevice, settings: &[(u8, u8)], configured: bool) -> Vec<UsbEndpoint> {
    (dev.interfaces.iter())
        .filter(|i| configured && i.alternate == setting(settings, i.number))
        .flat_map(|i| i.endpoints.iter().cloned())
        .collect()
}

/// What a request to endpoint 0 changes on the side of the controller
#[derive(Debug, PartialEq, Eq)]
enum Effect {
    None,
    /// Not for a machine to decide
    Forbidden,
    Configure(bool),
    Setting(u8, u8),
    /// The endpoint counts from the start again.
    Restart(u8),
}

fn effect(setup: &[u8; 8], configuration: u8) -> Effect {
    let value = u16::from_le_bytes([setup[2], setup[3]]);
    match (setup[0], setup[1]) {
        // The address belongs to the controller.
        (0, 5) => Effect::Forbidden,
        // Of the switches of the whole device only waking the computer. One of
        // the others is a test mode that ends with pulling it out.
        (0, 3) if value != 1 => Effect::Forbidden,
        (0, 9) if value == 0 => Effect::Configure(false),
        (0, 9) if value == u16::from(configuration) => Effect::Configure(true),
        (0, 9) => Effect::Forbidden,
        (1, 11) if value < 256 => Effect::Setting(setup[4], value as u8),
        (1, 11) => Effect::Forbidden,
        (2, 1) if value == 0 && setup[4] & 0x0f != 0 => Effect::Restart(setup[4]),
        _ => Effect::None,
    }
}

/// Endpoints to give up and to set up, and the settings from then on
fn plan(s: &Session, effect: &Effect) -> Option<(Vec<u8>, Vec<UsbEndpoint>, Vec<(u8, u8)>, bool)> {
    let now = in_use(&s.device, &s.settings, s.configured);
    let addresses = |list: &[UsbEndpoint]| list.iter().map(|e| e.address).collect::<Vec<_>>();
    Some(match *effect {
        Effect::Configure(on) => (addresses(&now), in_use(&s.device, &[], on), Vec::new(), on),
        Effect::Setting(interface, value) => {
            let old = endpoints(&s.device, interface, setting(&s.settings, interface))?;
            let new = endpoints(&s.device, interface, value).filter(|_| s.configured)?;
            let mut settings = s.settings.clone();
            settings.retain(|s| s.0 != interface);
            settings.push((interface, value));
            (addresses(old), new.to_vec(), settings, true)
        }
        Effect::Restart(address) => {
            let ep = now.iter().find(|e| e.address == address)?.clone();
            (alloc::vec![address], alloc::vec![ep], s.settings.clone(), s.configured)
        }
        Effect::None | Effect::Forbidden => return None,
    })
}

fn packet(s: &Session, endpoint: u8) -> Option<usize> {
    if endpoint == 0 {
        return Some(match s.device.speed {
            UsbSpeed::Super => 512,
            UsbSpeed::High => 64,
            _ => usize::from(s.device.max_packet_size),
        });
    }
    (in_use(&s.device, &s.settings, s.configured).iter())
        .find(|e| e.address == endpoint && e.attributes & 3 >= 2)
        .map(|e| usize::from(e.max_packet_size & 0x7ff))
}

/// `request`: endpoint, three bytes of nothing, length, setup, address of the
/// data
fn submit(token: u32, request: &[u8]) -> u32 {
    let (endpoint, length) = (request[0], u32::from_le_bytes(request[4..8].try_into().unwrap()) as usize);
    let setup: [u8; 8] = request[8..16].try_into().unwrap();
    let ptr = u64::from_le_bytes(request[16..24].try_into().unwrap());
    if length > lent::MOST {
        return FAILED;
    }
    let setup = (endpoint == 0).then_some(setup);
    let input = setup.map_or(endpoint, |s| s[0]) & 0x80 != 0;
    let data = if input || length == 0 {
        Vec::new()
    } else {
        match copy_user_bytes(ptr, length, lent::MOST) {
            Some(data) => data,
            None => return FAILED,
        }
    };
    let effect = setup.map_or(Effect::None, |s| {
        let configuration = change(token, |s| s.device.config_raw.get(5).copied().unwrap_or(0));
        effect(&s, configuration.unwrap_or(0))
    });
    if effect == Effect::Forbidden {
        return REFUSED;
    }
    let Some((handle, plan, packet)) = change(token, |s| Some((s.handle?, plan(s, &effect), packet(s, endpoint)))).flatten()
    else {
        return GONE;
    };
    if effect != Effect::None {
        let Some((old, new, settings, configured)) = plan else { return REFUSED };
        if lent::choose(handle, &old, &new).is_err() {
            return FAILED;
        }
        change(token, |s| (s.settings, s.configured) = (settings, configured));
    }
    let Some(packet) = packet else { return FAILED };
    if lent::start(handle, endpoint, packet, setup, &data, length).is_err() {
        return FAILED;
    }
    if endpoint == 0 {
        change(token, |s| s.control_since = Some(get_ticks()));
    }
    0
}

/// `request` as for `submit`, with the place for what arrived
fn reap(token: u32, handle: lent::Handle, request: &[u8]) -> u32 {
    let (endpoint, length) = (request[0], u32::from_le_bytes(request[4..8].try_into().unwrap()) as usize);
    let ptr = u64::from_le_bytes(request[16..24].try_into().unwrap());
    let mut out = alloc::vec![0u8; length.min(lent::MOST)];
    let result = match lent::progress(handle, endpoint, &mut out) {
        Ok(lent::Progress::Nothing) => NOTHING,
        Ok(lent::Progress::Waiting) => {
            let late = endpoint == 0
                && change(token, |s| s.control_since.is_some_and(|t| get_ticks().wrapping_sub(t) > CONTROL_TIME))
                    == Some(true);
            if !late {
                return WAITING;
            }
            let _ = lent::cancel(handle, 0);
            FAILED
        }
        Ok(lent::Progress::Refused) => REFUSED,
        Ok(lent::Progress::Failed) | Err(_) => FAILED,
        Ok(lent::Progress::Done(bytes)) => {
            // Without a place there is nothing to hand over, as after sending.
            let given = bytes.min(out.len());
            if given > 0 && !copy_to_user_bytes(ptr, &out[..given], given) {
                return FAILED;
            }
            bytes as u32
        }
    };
    if endpoint == 0 {
        change(token, |s| s.control_since = None);
    }
    result
}

/// Syscall 624. Only a virtual machine may ask, see the capabilities.
///
/// 0 list, 1 ask, 2 state, 3 submit, 4 reap, 5 cancel, 6 reset, 7 return
pub(crate) fn syscall(op: u32, which: u64, ptr: u64, len: u64) -> u32 {
    if op == 0 {
        let mut entries = list();
        entries.truncate((len as usize).min(entries.len()) / ENTRY * ENTRY);
        let size = entries.len();
        return if size == 0 || copy_to_user_bytes(ptr, &entries, size) { size as u32 } else { GONE };
    }
    if op == 1 {
        return ask(which).unwrap_or(GONE);
    }
    let Ok(token) = u32::try_from(which) else { return GONE };
    let tid = scheduler::current_tid();
    let Some((state, handle, speed)) =
        change(token, |s| (s.owner == tid).then_some((s.state, s.handle, s.device.speed))).flatten()
    else {
        return GONE;
    };
    if state == State::Return {
        return GONE;
    }
    let ready = handle.filter(|_| state == State::Lent);
    match op {
        2 => match state {
            State::Asked => 0,
            State::Lent => 2 + match speed {
                UsbSpeed::Low => 0,
                UsbSpeed::Full => 1,
                UsbSpeed::High => 2,
                UsbSpeed::Super => 3,
            },
            _ => 1,
        },
        3 | 4 => {
            let Some(handle) = ready else { return FAILED };
            let Some(request) = copy_user_bytes(ptr, 24, 24).filter(|_| len == 24) else { return FAILED };
            if op == 3 { submit(token, &request) } else { reap(token, handle, &request) }
        }
        5 => {
            let Some(handle) = ready else { return FAILED };
            if ptr == 0 {
                change(token, |s| s.control_since = None);
            }
            if ptr < 256 && lent::cancel(handle, ptr as u8).is_ok() { 0 } else { FAILED }
        }
        6 => {
            if ready.is_none() {
                return FAILED;
            }
            change(token, |s| if s.state == State::Lent { s.state = State::Reset });
            0
        }
        7 => {
            LENDING.lock().sessions.retain_mut(|s| s.token != token || leave(s));
            0
        }
        _ => GONE,
    }
}

#[cfg(feature = "kunit")]
pub(crate) fn test_requests(ctx: &mut crate::kunit::TestContext) {
    let effect = |raw: [u8; 8]| effect(&raw, 1);
    ctx.expect_true(effect([0x80, 6, 0, 1, 0, 0, 18, 0]) == Effect::None, "case 1");
    ctx.expect_true(effect([0, 5, 7, 0, 0, 0, 0, 0]) == Effect::Forbidden, "case 2");
    ctx.expect_true(effect([0, 3, 2, 0, 0, 1, 0, 0]) == Effect::Forbidden, "case 3");
    ctx.expect_true(effect([0, 3, 1, 0, 0, 0, 0, 0]) == Effect::None, "case 4");
    ctx.expect_true(effect([0, 9, 0, 0, 0, 0, 0, 0]) == Effect::Configure(false), "case 5");
    ctx.expect_true(effect([0, 9, 1, 0, 0, 0, 0, 0]) == Effect::Configure(true), "case 6");
    ctx.expect_true(effect([0, 9, 2, 0, 0, 0, 0, 0]) == Effect::Forbidden, "case 7");
    ctx.expect_true(effect([1, 11, 1, 0, 3, 0, 0, 0]) == Effect::Setting(3, 1), "case 8");
    ctx.expect_true(effect([1, 11, 1, 1, 3, 0, 0, 0]) == Effect::Forbidden, "case 9");
    ctx.expect_true(effect([2, 1, 0, 0, 0x81, 0, 0, 0]) == Effect::Restart(0x81), "case 10");
    ctx.expect_true(effect([2, 1, 0, 0, 0, 0, 0, 0]) == Effect::None, "case 11");
    let needed = crate::task::capabilities::required_cap(crate::syscall::SYS_AVM_USB);
    ctx.expect_true(needed == crate::task::capabilities::CAP_HYPERVISOR, "only for programs that may run machines");
    ctx.expect_true(plain("Stick\u{202e}\n 3.0 <b>") == "Stick 3.0 b", "case 12");
    ctx.expect_true(plain(&"x".repeat(200)).len() == NAME - 1, "case 13");
}

/// The machine can end at any time, also while its device is on the way.
#[cfg(feature = "kunit")]
pub(crate) fn test_states(ctx: &mut crate::kunit::TestContext) {
    let device = || UsbDevice {
        address: 9,
        speed: UsbSpeed::High,
        port: 7,
        controller: ControllerType::Xhci,
        max_packet_size: 64,
        vendor_id: 1,
        product_id: 2,
        usb_version: 0x200,
        device_revision: 1,
        device_class: [0; 3],
        ep0_descriptor_size: 64,
        class: 0,
        subclass: 0,
        protocol: 0,
        num_configs: 1,
        interfaces: Vec::new(),
        config_raw: Vec::new(),
    };
    let handle = lent::test_handle();
    let session = |state| Session {
        token: 5,
        owner: 1,
        machine: [0; 32],
        user: 0,
        wanted: handle,
        device: device(),
        name: String::new(),
        state,
        busy: false,
        asked: 0,
        handle: None,
        settings: Vec::new(),
        configured: true,
        control_since: None,
    };
    let result = || Some((device(), handle));

    let mut all = alloc::vec![session(State::Allowed)];
    ctx.expect_true(begin(&mut all[0]) == State::Allowed, "the worker takes it");
    pulled(&mut all, 7);
    ctx.expect_true(finish(&mut all, 5, result()).is_none(), "the loan has the device");
    ctx.expect_true(all.len() == 1 && all[0].state == State::Lent && !all[0].busy, "lent");

    // The machine ends before the drivers of the system let go.
    let mut all = alloc::vec![session(State::Allowed)];
    begin(&mut all[0]);
    all.retain_mut(leave);
    pulled(&mut all, 7);
    ctx.expect_true(all.len() == 1, "the loan stays until the worker is through");
    ctx.expect_true(finish(&mut all, 5, result()).is_none(), "the loan still has the device");
    ctx.expect_true(all.len() == 1 && all[0].state == State::Return, "the next round returns it");
    ctx.expect_true(begin(&mut all[0]) == State::Return, "the worker returns it");

    let mut all = alloc::vec![session(State::Lent)];
    pulled(&mut all, 8);
    ctx.expect_true(all.len() == 1, "another port");
    pulled(&mut all, 7);
    ctx.expect_true(all.is_empty(), "pulled out while lent");
    ctx.expect_true(finish(&mut all, 5, result()).is_some(), "a device without a loan is not lost");

    let mut all = alloc::vec![session(State::Allowed)];
    begin(&mut all[0]);
    ctx.expect_true(finish(&mut all, 5, None).is_none() && all.is_empty(), "the reset failed");
}
