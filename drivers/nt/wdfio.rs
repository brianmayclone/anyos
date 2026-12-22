// SPDX-License-Identifier: MIT
//! Framework objects beside device and interrupts: registry keys, request
//! queues, deferred calls, fixed-size memory and device properties.
//!
//! All keys of a driver show the same settings, those of its package. No
//! program opens a driver's device yet, so queues never receive a request.
use super::{
    context, kernel, memory,
    objects::unicode,
    storport::{field, set},
    system,
    wdf::{
        self, call, create, hand_out, host, object, text, Kind, DISPATCH, INVALID, NOT_FOUND,
        NO_MEMORY, OK, UNSUPPORTED,
    },
};
use alloc::{string::String, vec::Vec};

extern "win64" fn nothing() -> u64 {
    0
}
extern "win64" fn unsupported() -> u32 {
    UNSUPPORTED
}
extern "win64" fn not_found() -> u32 {
    NOT_FOUND
}

// ---- registry ---------------------------------------------------------------------------
const SMALL: u32 = 0x8000_0005; // STATUS_BUFFER_OVERFLOW
unsafe fn value(name: *const u8) -> Option<String> {
    let name = unicode(name);
    let values = &*host().values.get();
    values.iter().find(|(k, _)| k.eq_ignore_ascii_case(&name)).map(|(_, v)| v.clone())
}
unsafe fn store(name: *const u8, text: String) -> u32 {
    let name = unicode(name);
    let values = &mut *host().values.get();
    match values.iter_mut().find(|(k, _)| k.eq_ignore_ascii_case(&name)) {
        Some((_, v)) => *v = text,
        None => values.push((name, text)),
    }
    OK
}
/// Type and bytes of a setting: number, bytes or text
unsafe fn raw(name: *const u8) -> Option<(u32, Vec<u8>)> {
    Some(setting(&value(name)?))
}
pub(super) fn setting(text: &str) -> (u32, Vec<u8>) {
    if let Ok(n) = text.trim().parse::<u32>() {
        return (4, n.to_le_bytes().to_vec());
    }
    if let Some(hex) = text.strip_prefix("hex:") {
        let digits: Vec<u32> = hex.chars().filter_map(|c| c.to_digit(16)).collect();
        return (3, digits.chunks_exact(2).map(|p| (p[0] << 4 | p[1]) as u8).collect());
    }
    (1, text.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect())
}
unsafe extern "win64" fn key_of_device(
    _: u64, _device: u64, _kind: u32, _access: u32, attributes: *const u8, out: *mut u64,
) -> u32 {
    hand_out(create(Kind::Key, attributes, host().state().driver), out)
}
unsafe extern "win64" fn key_of_driver(
    _: u64, driver: u64, _access: u32, attributes: *const u8, out: *mut u64,
) -> u32 {
    hand_out(create(Kind::Key, attributes, driver), out)
}
unsafe extern "win64" fn key_open(
    _: u64, _parent: u64, _name: u64, _access: u32, attributes: *const u8, out: *mut u64,
) -> u32 {
    hand_out(create(Kind::Key, attributes, host().state().driver), out)
}
unsafe extern "win64" fn key_close(_: u64, key: u64) {
    wdf::delete(key);
}
unsafe extern "win64" fn query_value(
    _: u64, _key: u64, name: *const u8, room: u32, out: *mut u8, used: *mut u32, kind: *mut u32,
) -> u32 {
    let Some((k, data)) = raw(name) else { return NOT_FOUND };
    if !used.is_null() {
        used.write(data.len() as u32);
    }
    if !kind.is_null() {
        kind.write(k);
    }
    if out.is_null() || (room as usize) < data.len() {
        return SMALL;
    }
    out.copy_from_nonoverlapping(data.as_ptr(), data.len());
    OK
}
unsafe extern "win64" fn query_memory(
    _: u64, _key: u64, name: *const u8, _pool: u32, attributes: *const u8, out: *mut u64, kind: *mut u32,
) -> u32 {
    let Some((k, bytes)) = raw(name) else { return NOT_FOUND };
    if !kind.is_null() {
        kind.write(k);
    }
    hand_out(memory_with(&bytes, attributes), out)
}
/// A memory object with this content
unsafe fn memory_with(bytes: &[u8], attributes: *const u8) -> Result<u64, u32> {
    let data = memory::allocate(bytes.len());
    if data.is_null() {
        return Err(NO_MEMORY);
    }
    data.copy_from_nonoverlapping(bytes.as_ptr(), bytes.len());
    let kind = Kind::Memory { data: data as u64, bytes: bytes.len(), own: true };
    create(kind, attributes, host().state().driver)
}
unsafe extern "win64" fn query_string(_: u64, _key: u64, name: *const u8, string: u64) -> u32 {
    let Some(text) = value(name) else { return NOT_FOUND };
    let Kind::Text { counted } = &mut object(string).kind else { return INVALID };
    let units: Vec<u16> = text.encode_utf16().chain([0]).collect();
    let p = memory::allocate(units.len() * 2);
    if p.is_null() {
        return NO_MEMORY;
    }
    p.copy_from_nonoverlapping(units.as_ptr().cast(), units.len() * 2);
    memory::free(counted[1] as *mut u8);
    let n = units.len() as u64 * 2;
    *counted = [(n - 2) | n << 16, p as u64];
    OK
}
unsafe extern "win64" fn query_number(_: u64, _key: u64, name: *const u8, out: *mut u32) -> u32 {
    match raw(name) {
        Some((4, n)) => {
            out.write(field(n.as_ptr(), 0));
            OK
        }
        Some(_) => 0xc000_0024, // STATUS_OBJECT_TYPE_MISMATCH
        None => NOT_FOUND,
    }
}
unsafe extern "win64" fn assign_memory(
    _: u64, _key: u64, name: *const u8, _kind: u32, handle: u64, part: *const usize,
) -> u32 {
    let Kind::Memory { data, bytes, .. } = object(handle).kind else { return INVALID };
    let all = core::slice::from_raw_parts(data as *const u8, bytes);
    let all = if part.is_null() {
        all
    } else {
        // Offset and length
        let (at, n) = (part.read(), part.add(1).read());
        let Some(piece) = at.checked_add(n).and_then(|end| all.get(at..end)) else { return INVALID };
        piece
    };
    let mut text = String::from("hex:");
    all.iter().for_each(|b| text.push_str(&alloc::format!("{:02x}", b)));
    store(name, text)
}
unsafe extern "win64" fn assign_text(_: u64, _key: u64, name: *const u8, text: *const u8) -> u32 {
    store(name, unicode(text))
}
unsafe extern "win64" fn assign_number(_: u64, _key: u64, name: *const u8, n: u32) -> u32 {
    store(name, alloc::format!("{}", n))
}
unsafe extern "win64" fn assign_value(
    _: u64, _key: u64, name: *const u8, kind: u32, bytes: u32, data: *const u8,
) -> u32 {
    let all = core::slice::from_raw_parts(data, bytes as usize);
    let text = match (kind, all) {
        (4, [a, b, c, d]) => alloc::format!("{}", u32::from_le_bytes([*a, *b, *c, *d])),
        (1 | 2, _) => {
            let units: Vec<u16> = all.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
            String::from_utf16_lossy(&units).trim_end_matches('\0').into()
        }
        _ => {
            let mut text = String::from("hex:");
            all.iter().for_each(|b| text.push_str(&alloc::format!("{:02x}", b)));
            text
        }
    };
    store(name, text)
}
unsafe extern "win64" fn remove_value(_: u64, _key: u64, name: *const u8) -> u32 {
    let name = unicode(name);
    let values = &mut *host().values.get();
    let before = values.len();
    values.retain(|(k, _)| !k.eq_ignore_ascii_case(&name));
    if values.len() < before { OK } else { NOT_FOUND }
}
unsafe extern "win64" fn key_create(
    _: u64, _parent: u64, _name: u64, _access: u32, _options: u32, made: *mut u32,
    attributes: *const u8, out: *mut u64,
) -> u32 {
    if !made.is_null() {
        made.write(2); // the key exists already
    }
    hand_out(create(Kind::Key, attributes, host().state().driver), out)
}
unsafe extern "win64" fn copy_in(_: u64, handle: u64, at: usize, from: *const u8, n: usize) -> u32 {
    let Kind::Memory { data, bytes, .. } = object(handle).kind else { return INVALID };
    if at.checked_add(n).is_none_or(|end| end > bytes) {
        return 0xc000_0023; // STATUS_BUFFER_TOO_SMALL
    }
    core::ptr::copy(from, (data as *mut u8).add(at), n);
    OK
}
/// The lock of any object. Only a thread that waits leaves the gate, so there
/// is something to do only for such threads.
unsafe extern "win64" fn object_lock(_: u64, handle: u64) {
    context::wait(None, || context::irql() >= 2 || !object(handle).locked);
    object(handle).locked = true;
}
unsafe extern "win64" fn object_unlock(_: u64, handle: u64) {
    object(handle).locked = false;
}
unsafe extern "win64" fn string_create(
    _: u64, from: *const u8, attributes: *const u8, out: *mut u64,
) -> u32 {
    hand_out(text(&unicode(from), attributes), out)
}
unsafe extern "win64" fn registry_path(_: u64, _driver: u64) -> u64 {
    let path = "\\Registry\\Machine\\System\\CurrentControlSet\\Services\\";
    let name = host().name.trim_start_matches("Windows: ");
    let all: Vec<u16> = path.encode_utf16().chain(name.encode_utf16()).chain([0]).collect();
    // The text stays valid as long as the driver object, and that stays.
    all.leak().as_ptr() as u64
}

// ---- device -----------------------------------------------------------------------------------
unsafe extern "win64" fn driver_of(_: u64, _object: u64) -> u64 {
    host().state().driver
}
unsafe extern "win64" fn device_of(_: u64, _object: u64) -> u64 {
    host().state().device
}
unsafe extern "win64" fn failed(_: u64, _device: u64, _action: u32) {
    context::abandon("driver reports its device as failed")
}
/// Hardware identifiers, bus number and address of the device
unsafe extern "win64" fn property(
    _: u64, _device: u64, id: u32, _pool: u32, attributes: *const u8, out: *mut u64,
) -> u32 {
    let p = &host().device;
    let data = match id {
        1 => {
            let own = alloc::format!("PCI\\VEN_{:04X}&DEV_{:04X}", p.vendor_id, p.device_id);
            let mut list = String::new();
            if let Some([vendor, device]) = p.subsystem {
                let part = alloc::format!("{}&SUBSYS_{:04X}{:04X}", own, device, vendor);
                list.push_str(&alloc::format!("{}&REV_{:02X}\0{}\0", part, p.revision_id, part));
            }
            list.push_str(&alloc::format!("{}&REV_{:02X}\0{}\0\0", own, p.revision_id, own));
            list.encode_utf16().flat_map(u16::to_le_bytes).collect()
        }
        14 => u32::from(p.bus).to_le_bytes().to_vec(),
        16 => (u32::from(p.device) << 16 | u32::from(p.function)).to_le_bytes().to_vec(),
        _ => return NOT_FOUND,
    };
    hand_out(memory_with(&data, attributes), out)
}
/// The framework part of a driver whose device belongs to NDIS
unsafe extern "win64" fn miniport_device(
    _: u64, driver: u64, attributes: *const u8, device: u64, _attached: u64, _physical: u64, out: *mut u64,
) -> u32 {
    let kind = Kind::Device { pnp: [0; 18], object: device, control: false };
    let result = create(kind, attributes, driver);
    if let Ok(handle) = result {
        host().state().device = handle;
    }
    hand_out(result, out)
}
unsafe extern "win64" fn target_create(_: u64, device: u64, attributes: *const u8, out: *mut u64) -> u32 {
    hand_out(create(Kind::Target, attributes, device), out)
}
unsafe extern "win64" fn interrupt_info(_: u64, handle: u64, out: *mut u8) {
    let s = host().state();
    let i = s.interrupts.iter().position(|h| *h == handle).unwrap_or(0);
    let vector = s.messages.get(i).map_or(0, |m| m.vector);
    out.add(4).write_bytes(0, 0x3c);
    set(out, 0x10, 1u64);
    set(out, 0x1c, i as u32);
    set(out, 0x20, u32::from(vector));
    set(out, 0x24, 5u8);
    set(out, 0x28, 1u32); // latched
    set(out, 0x30, 1u8);
}
unsafe extern "win64" fn queue_create(
    _: u64, device: u64, config: *const u8, attributes: *const u8, out: *mut u64,
) -> u32 {
    let queue = alloc::boxed::Box::new(super::wdfusb::Queue::new(config));
    let result = create(Kind::Queue(queue), attributes, device);
    if let Ok(handle) = result {
        let s = &mut host().state().usb;
        s.queues.push(handle);
        if field::<u8>(config, 0x0d) != 0 && device == host().state().device {
            s.default = handle;
        }
    }
    match result {
        // The driver may pass no address for its default queue.
        Ok(_) if out.is_null() => OK,
        result => hand_out(result, out),
    }
}

// ---- deferred calls ------------------------------------------------------------------------------
unsafe extern "win64" fn call_create(
    _: u64, config: *const u8, attributes: *const u8, out: *mut u64,
) -> u32 {
    let block = memory::allocate(0x40);
    if block.is_null() {
        return NO_MEMORY;
    }
    let kind = Kind::Call { run: field(config, 0x08), block: block as u64 };
    let result = create(kind, attributes, 0);
    if let Ok(handle) = result {
        kernel::init_dpc(block, call_run as *const () as u64, handle);
    }
    hand_out(result, out)
}
unsafe extern "win64" fn call_run(_block: u64, handle: u64, _: u64, _: u64) {
    if let Kind::Call { run, .. } = object(handle).kind {
        call!(run, handle);
    }
}
unsafe extern "win64" fn call_queue(_: u64, handle: u64) -> u8 {
    match object(handle).kind {
        Kind::Call { block, .. } => context::defer(block as usize, 0, 0).into(),
        _ => 0,
    }
}
unsafe extern "win64" fn call_block(_: u64, handle: u64) -> u64 {
    match object(handle).kind {
        Kind::Call { block, .. } => block,
        _ => 0,
    }
}

// ---- memory ------------------------------------------------------------------------------------------
unsafe extern "win64" fn copy_out(_: u64, handle: u64, at: usize, out: *mut u8, n: usize) -> u32 {
    let Kind::Memory { data, bytes, .. } = object(handle).kind else { return INVALID };
    if at.checked_add(n).is_none_or(|end| end > bytes) {
        return 0xc000_0023; // STATUS_BUFFER_TOO_SMALL
    }
    core::ptr::copy((data as *const u8).add(at), out, n);
    OK
}
unsafe extern "win64" fn pool_create(
    _: u64, attributes: *const u8, bytes: usize, _pool: u32, inner: *const u8, _tag: u32, out: *mut u64,
) -> u32 {
    // The attributes of its blocks are used again for each of them.
    let mut keep = [0u8; 0x38];
    if !inner.is_null() {
        keep.as_mut_ptr().copy_from_nonoverlapping(inner, keep.len());
    }
    hand_out(create(Kind::Pool { bytes, inner: keep }, attributes, host().state().driver), out)
}
unsafe extern "win64" fn pool_take(_: u64, pool: u64, out: *mut u64) -> u32 {
    let Kind::Pool { bytes, inner } = &object(pool).kind else { return INVALID };
    let data = memory::allocate(*bytes);
    if data.is_null() {
        return NO_MEMORY;
    }
    let attributes = if field::<u32>(inner.as_ptr(), 0) != 0 { inner.as_ptr() } else { core::ptr::null() };
    let kind = Kind::Memory { data: data as u64, bytes: *bytes, own: true };
    hand_out(create(kind, attributes, pool), out)
}
unsafe extern "win64" fn longest(_: u64, dma: u64) -> usize {
    match object(dma).kind {
        Kind::Dma { longest } => longest,
        _ => 0,
    }
}
unsafe extern "win64" fn adapter(_: u64, _dma: u64, _direction: u32) -> u64 {
    system::dma_adapter(0, 0, core::ptr::null_mut()) as u64
}
unsafe extern "win64" fn absent(_: u64, _driver: u64, _name: u64, index: u32, _: u8) -> u32 {
    crate::serial_println!("NT driver: driver misses framework function {}", index);
    UNSUPPORTED
}

pub(super) fn fill(t: &mut [usize]) {
    const _: u8 = DISPATCH;
    macro_rules! entries {
        ($($i:literal => $f:expr),* $(,)?) => { $(t[$i] = $f as *const () as usize;)* };
    }
    entries!(
        26 => nothing, // shutdown notification
        32 => nothing, // no device below
        34 => unsupported,
        39 => driver_of,
        48 => key_of_device,
        52 => nothing,
        57 => nothing,
        61 => nothing,
        62 => nothing,
        77 => nothing, // interfaces: nobody looks for them
        82 => property,
        87 => failed,
        95 => longest,
        97 => nothing,
        111 => call_create,
        112 => call_queue,
        114 => wdf::parent_of,
        115 => call_block,
        117 => registry_path,
        119 => key_of_driver,
        149 => interrupt_info,
        151 => device_of,
        152 => queue_create,
        154 => nothing,
        157 => device_of,
        164 => nothing,
        167 => target_create,
        168 => not_found, // other devices cannot be opened
        169 => nothing,
        170 => nothing,
        172 => nothing,
        174 => device_of,
        177 => unsupported,
        196 => copy_out,
        197 => copy_in,
        230 => key_create,
        234 => remove_value,
        241 => assign_value,
        310 => object_lock,
        311 => object_unlock,
        198 => pool_create,
        199 => pool_take,
        200 => miniport_device,
        229 => key_open,
        231 => key_close,
        235 => query_value,
        236 => query_memory,
        239 => query_string,
        240 => query_number,
        242 => assign_memory,
        244 => assign_text,
        246 => assign_number,
        247 => unsupported, // requests of the driver itself
        308 => string_create,
        384 => longest,
        385 => adapter,
        425 => unsupported, // power framework
        452 => absent,
    );
}
