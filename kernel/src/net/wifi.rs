//! Radio control and bounded scan results. Handshake state lives in
//! libwifi in userspace or in full-MAC firmware, never in the USB RX lock.
//! Late completions carry a generation, including after hot unplug.
use crate::sync::spinlock::Spinlock;
use alloc::vec::Vec;
use libwifi::{Beacon, WifiSecurity, SCAN_LIMIT};

/// WiFi driver state machine.
#[derive(Debug, Clone)]
pub enum WifiState {
    Disconnected,
    Scanning,
    Associating {
        bssid: [u8; 6],
        ssid: [u8; 32],
        ssid_len: usize,
        channel: u8,
    },
    Authenticating {
        bssid: [u8; 6],
        ssid: [u8; 32],
        ssid_len: usize,
    },
    Connected {
        bssid: [u8; 6],
        ssid: [u8; 32],
        ssid_len: usize,
        channel: u8,
    },
}

/// Information about a scanned BSS (access point).
#[derive(Debug, Clone)]
pub struct BssInfo {
    pub bssid: [u8; 6],
    pub ssid: [u8; 32],
    pub ssid_len: usize,
    pub channel: u8,
    pub rssi: i8,
    pub security: WifiSecurity,
}

/// A ready driver provides nonblocking work submission. Return success
/// only after accepting the work. Copy all borrowed arguments before return.
/// No callbacks below execute with the management lock held.
pub trait Radio: Sync {
    fn scan(&self, generation: u64) -> bool;
    /// Transition requires SAE and PMF, without automatic PSK fallback.
    fn supports(&self, security: WifiSecurity) -> bool;
    fn join(&self, generation: u64, bss: &BssInfo, credential: &[u8]) -> bool;
    fn cancel(&self, generation: u64);
}

struct Management {
    radio: Option<&'static dyn Radio>,
    generation: u64,
    state: WifiState,
    results: Vec<BssInfo>,
    started: u32,
}

static MGMT: Spinlock<Management> = Spinlock::new(Management {
    radio: None,
    generation: 0,
    state: WifiState::Disconnected,
    results: Vec::new(),
    started: 0,
});

pub fn available() -> bool {
    MGMT.lock().radio.is_some()
}

/// Called only after firmware, MAC, data path and driver worker are ready.
/// Each adapter must have its own stable, non-zero-sized state object.
pub fn attach(radio: &'static dyn Radio) -> bool {
    if core::mem::size_of_val(radio) == 0 {
        return false;
    }
    let mut m = MGMT.lock();
    if m.radio.is_some() {
        return false;
    }
    m.radio = Some(radio);
    true
}

pub fn detach(radio: &'static dyn Radio) {
    let mut m = MGMT.lock();
    // Vtables may be duplicated across codegen units. Only the address
    // of the driver's static state identifies the attached adapter.
    if m.radio.is_some_and(|r| core::ptr::addr_eq(r, radio)) {
        m.radio = None;
        m.generation = m.generation.wrapping_add(1);
        m.state = WifiState::Disconnected;
        m.results.clear();
    }
}

fn begin(m: &mut Management, state: WifiState) -> u64 {
    m.generation = m.generation.wrapping_add(1);
    m.started = crate::arch::hal::timer_current_ticks();
    m.state = state;
    m.generation
}

/// Enforce timeouts before consuming callbacks as well as when polling.
/// Expire the operation under the same lock as its transition. A cancel
/// callback may synchronously re-enter management, so drop the lock first.
fn current() -> impl core::ops::DerefMut<Target = Management> + 'static {
    loop {
        let mut m = MGMT.lock();
        let timeout = match m.state {
            WifiState::Scanning => 5,
            WifiState::Associating { .. } | WifiState::Authenticating { .. } => 30,
            _ => return m,
        };
        let elapsed = crate::arch::hal::timer_current_ticks().wrapping_sub(m.started);
        if u64::from(elapsed) < timeout * crate::arch::hal::timer_frequency_hz() {
            return m;
        }
        let (radio, id) = (m.radio, m.generation);
        if matches!(m.state, WifiState::Scanning) {
            m.results.clear();
        }
        m.state = WifiState::Disconnected;
        drop(m);
        if let Some(radio) = radio {
            radio.cancel(id);
        }
    }
}

pub fn start_scan() -> bool {
    let (radio, id) = {
        let mut m = current();
        let Some(radio) = m.radio else { return false };
        if !matches!(m.state, WifiState::Disconnected) {
            return false;
        }
        m.results.clear();
        (radio, begin(&mut m, WifiState::Scanning))
    };
    if radio.scan(id) {
        return true;
    }
    complete_scan(id);
    false
}

pub fn report_bss(id: u64, frame: &[u8], rssi: i8, channel: u8) {
    if frame.len() < 36
        || !matches!(frame[0], 0x80 | 0x50)
        || frame[10..16] != frame[16..22]
        || frame[16] & 1 != 0
        || frame[16..22] == [0; 6]
    {
        return;
    }
    let Some(ie) = Beacon::parse(u16::from_le_bytes([frame[34], frame[35]]), &frame[36..]) else {
        return;
    };
    let Some(name) = ie.ssid else { return };
    let mut bss = BssInfo {
        bssid: frame[16..22].try_into().unwrap(),
        ssid: [0; 32],
        ssid_len: name.len(),
        channel: ie.channel.unwrap_or(channel),
        rssi,
        security: ie.security(),
    };
    bss.ssid[..name.len()].copy_from_slice(name);
    let mut m = current();
    if id != m.generation || !matches!(m.state, WifiState::Scanning) {
        return;
    }
    if let Some(old) = m.results.iter_mut().find(|r| r.bssid == bss.bssid) {
        if name.is_empty() && old.security == bss.security {
            bss.ssid = old.ssid;
            bss.ssid_len = old.ssid_len;
        }
        *old = bss;
    } else if m.results.len() < SCAN_LIMIT {
        m.results.push(bss);
    }
}

pub fn complete_scan(id: u64) {
    let mut m = current();
    if m.generation == id && matches!(m.state, WifiState::Scanning) {
        m.state = WifiState::Disconnected;
    }
}

pub fn get_scan_results() -> Vec<BssInfo> {
    current().results.clone()
}

/// The original ABI only specifies an SSID and an optional PSK. It cannot
/// express SAE, enterprise credentials or an explicit legacy WPA policy.
pub fn connect(ssid: &[u8], credential: &[u8]) -> bool {
    if !(1..=32).contains(&ssid.len()) {
        return false;
    }
    let security = match credential.len() {
        0 => WifiSecurity::Open,
        8..=63 if credential.iter().all(|b| (32..=126).contains(b)) => WifiSecurity::Wpa2Personal,
        64 if credential.iter().all(u8::is_ascii_hexdigit) => WifiSecurity::Wpa2Personal,
        _ => return false,
    };
    join(ssid, security, None, credential)
}

pub fn supports(security: WifiSecurity) -> bool {
    let radio = current().radio;
    radio.is_some_and(|r| r.supports(security))
}

/// Bind a UI selection to the observed AP, including its authentication mode.
pub fn join(ssid: &[u8], security: WifiSecurity, peer: Option<[u8; 6]>, credential: &[u8]) -> bool {
    if !(1..=32).contains(&ssid.len()) || !security.accepts(credential) {
        return false;
    }
    let (radio, generation, bss) = {
        let m = current();
        let Some(radio) = m.radio else { return false };
        if !matches!(m.state, WifiState::Disconnected) {
            return false;
        }
        let matches = m
            .results
            .iter()
            .filter(|b| &b.ssid[..b.ssid_len] == ssid && peer.is_none_or(|p| p == b.bssid));
        if matches.clone().any(|b| b.security != security) {
            return false;
        }
        let Some(bss) = matches.max_by_key(|b| b.rssi).cloned() else {
            return false;
        };
        (radio, m.generation, bss)
    };
    if !radio.supports(security) {
        return false;
    }
    let id = {
        let mut m = current();
        // The adapter and the selected scan must still be the same after
        // the driver call. Hotplug or a competing scan invalidates both.
        if m.generation != generation
            || !matches!(m.state, WifiState::Disconnected)
            || !m.radio.is_some_and(|r| core::ptr::addr_eq(r, radio))
        {
            return false;
        }
        begin(
            &mut m,
            WifiState::Associating {
                bssid: bss.bssid,
                ssid: bss.ssid,
                ssid_len: bss.ssid_len,
                channel: bss.channel,
            },
        )
    };
    if radio.join(id, &bss, credential) {
        return true;
    }
    link_down(id);
    false
}

pub fn associated(id: u64, peer: [u8; 6]) {
    let mut m = current();
    let WifiState::Associating {
        bssid,
        ssid,
        ssid_len,
        ..
    } = m.state
    else {
        return;
    };
    if m.generation == id && peer == bssid {
        m.state = WifiState::Authenticating {
            bssid,
            ssid,
            ssid_len,
        };
    }
}

/// A successful association alone is insufficient. Driver calls this only
/// after protected RX/TX (including replay protection) is active on the peer.
pub fn port_authorized(id: u64, peer: [u8; 6], security: WifiSecurity) {
    let mut m = current();
    let WifiState::Authenticating {
        bssid,
        ssid,
        ssid_len,
    } = m.state
    else {
        return;
    };
    if m.generation != id || peer != bssid {
        return;
    }
    let Some(bss) = m
        .results
        .iter()
        .find(|b| b.bssid == bssid && b.security == security)
    else {
        return;
    };
    m.state = WifiState::Connected {
        bssid,
        ssid,
        ssid_len,
        channel: bss.channel,
    };
}

pub fn link_down(id: u64) {
    let mut m = current();
    if id == m.generation {
        m.state = WifiState::Disconnected;
    }
}

pub fn disconnect() {
    let (radio, id) = {
        let mut m = current();
        if matches!(m.state, WifiState::Disconnected) {
            return;
        }
        m.state = WifiState::Disconnected;
        (m.radio, m.generation)
    };
    if let Some(radio) = radio {
        radio.cancel(id);
    }
}

pub fn get_state() -> WifiState {
    current().state.clone()
}

pub fn is_connected() -> bool {
    // A link query from the driver must never call back into it.
    matches!(MGMT.lock().state, WifiState::Connected { .. })
}

/// Frame control for Authentication frame (type=management, subtype=0x0B).
const FC_AUTH: [u8; 2] = [0xB0, 0x00];
/// Frame control for Association Request (type=management, subtype=0x00).
const FC_ASSOC_REQ: [u8; 2] = [0x00, 0x00];
/// Frame control for Probe Request (type=management, subtype=0x04).
const FC_PROBE_REQ: [u8; 2] = [0x40, 0x00];

/// Write a 6-byte 802.11 MAC header address field into `buf` at `offset`.
fn write_addr(buf: &mut [u8], offset: usize, addr: &[u8; 6]) {
    buf[offset..offset + 6].copy_from_slice(addr);
}

/// Build a wildcard Probe Request frame (all channels, broadcast SSID).
/// Do not pad with zeroes: the AP would interpret them as extra SSID tags.
pub fn build_probe_request(our_mac: &[u8; 6]) -> [u8; 36] {
    let broadcast = [0xFFu8; 6];
    let mut frame = [0u8; 36];

    // Frame Control: Probe Request
    frame[0..2].copy_from_slice(&FC_PROBE_REQ);
    // Duration: 0
    frame[2] = 0;
    frame[3] = 0;
    // Address 1: broadcast
    write_addr(&mut frame, 4, &broadcast);
    // Address 2: our MAC
    write_addr(&mut frame, 10, our_mac);
    // Address 3: broadcast BSSID
    write_addr(&mut frame, 16, &broadcast);
    // Sequence Control: 0
    frame[22] = 0;
    frame[23] = 0;

    // Frame body: SSID element (wildcard = length 0)
    // Element ID=0 (SSID), Length=0
    frame[24] = 0; // Element ID: SSID
    frame[25] = 0; // Length: 0 (wildcard)

    // Supported Rates element (Element ID=1)
    // Rates: 1, 2, 5.5, 11, 6, 9, 12, 18 Mbps (basic set)
    frame[26] = 1; // Element ID: Supported Rates
    frame[27] = 8; // Length
    frame[28] = 0x82; // 1 Mbps   (basic)
    frame[29] = 0x84; // 2 Mbps   (basic)
    frame[30] = 0x8B; // 5.5 Mbps (basic)
    frame[31] = 0x96; // 11 Mbps  (basic)
    frame[32] = 0x0C; // 6 Mbps
    frame[33] = 0x12; // 9 Mbps
    frame[34] = 0x18; // 12 Mbps
    frame[35] = 0x24; // 18 Mbps

    frame
}

/// Build an Open System Authentication Request frame.
/// Returns a 30-byte fixed-size array.
///
/// Authentication frame body:
///   Authentication Algorithm Number = 0 (Open System)
///   Authentication Transaction Sequence Number = 1 (request)
///   Status Code = 0 (reserved in request)
pub fn build_auth_request(bssid: &[u8; 6], our_mac: &[u8; 6], seq: u16) -> [u8; 30] {
    let mut frame = [0u8; 30];

    // Frame Control: Authentication
    frame[0..2].copy_from_slice(&FC_AUTH);
    // Duration
    frame[2] = 0;
    frame[3] = 0;
    // Address 1: AP (destination)
    write_addr(&mut frame, 4, bssid);
    // Address 2: our MAC (source)
    write_addr(&mut frame, 10, our_mac);
    // Address 3: BSSID
    write_addr(&mut frame, 16, bssid);
    // Sequence Control
    let seq_ctrl = (seq << 4) & 0xFFF0;
    let seq_bytes = seq_ctrl.to_le_bytes();
    frame[22] = seq_bytes[0];
    frame[23] = seq_bytes[1];

    // Authentication Algorithm: Open System (0)
    frame[24] = 0x00;
    frame[25] = 0x00;
    // Authentication Transaction Sequence: 1
    frame[26] = 0x01;
    frame[27] = 0x00;
    // Status Code: 0 (success/reserved in request)
    frame[28] = 0x00;
    frame[29] = 0x00;

    frame
}

/// Use the actual negotiated IEs from the client, including PMF and RSNXE.
pub fn build_assoc_request(
    bssid: &[u8; 6],
    our_mac: &[u8; 6],
    ssid: &[u8],
    security_ies: &[u8],
    seq: u16,
) -> Option<Vec<u8>> {
    let ssid_len = ssid.len();
    if !(1..=32).contains(&ssid_len) || security_ies.len() > 512 {
        return None;
    }
    let mut frame = Vec::with_capacity(24 + 4 + 2 + ssid_len + 12 + 26);

    // 802.11 header (24 bytes)
    frame.extend_from_slice(&FC_ASSOC_REQ);
    frame.push(0x00); // Duration lo
    frame.push(0x00); // Duration hi
    frame.extend_from_slice(bssid); // Address 1: AP
    frame.extend_from_slice(our_mac); // Address 2: STA
    frame.extend_from_slice(bssid); // Address 3: BSSID
    let seq_ctrl = (seq << 4) & 0xFFF0;
    frame.extend_from_slice(&seq_ctrl.to_le_bytes());

    // Capability Information: ESS(bit0) | Privacy(bit4) | ShortPreamble(bit5) | ShortSlotTime(bit10)
    // = 0x0431
    frame.push(if security_ies.is_empty() { 0x21 } else { 0x31 });
    frame.push(0x04);

    // Listen Interval: 10 TBTT
    frame.push(0x0A);
    frame.push(0x00);

    // SSID element
    frame.push(0x00); // Element ID: SSID
    frame.push(ssid_len as u8); // Length
    frame.extend_from_slice(ssid);

    // Supported Rates (same as probe request)
    frame.push(0x01); // Element ID
    frame.push(0x08); // Length = 8
    frame.extend_from_slice(&[0x82, 0x84, 0x8B, 0x96, 0x0C, 0x12, 0x18, 0x24]);

    // Extended Supported Rates (54 Mbps, etc.)
    frame.push(0x32); // Element ID: Extended Supported Rates
    frame.push(0x04); // Length = 4
    frame.extend_from_slice(&[0x30, 0x48, 0x60, 0x6C]); // 24, 36, 48, 54 Mbps

    frame.extend_from_slice(security_ies);
    Some(frame)
}
