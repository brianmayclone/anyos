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
    /// A network in transition also admits stations that only know WPA2.
    fn supports(&self, security: WifiSecurity) -> bool;
    fn join(&self, generation: u64, bss: &BssInfo, credential: &[u8]) -> bool;
    fn cancel(&self, generation: u64);
}

/// Why the last attempt to join a network ended. The numbers are part of the
/// system call.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum Refusal {
    None = 0,
    /// The password cannot belong to this network.
    Password = 1,
    /// The access point now announces another name, or is gone.
    Name = 2,
    /// The access point now announces another protection.
    Protection = 3,
    /// The network demands something that the driver does not offer.
    Unsupported = 4,
    /// The access point did not let the station in.
    Association = 5,
    /// The access point has another key, most likely from another password.
    Handshake = 6,
    /// It ended while the keys were exchanged. Nothing points to the password.
    Interrupted = 7,
}

struct Management {
    radio: Option<&'static dyn Radio>,
    generation: u64,
    state: WifiState,
    results: Vec<BssInfo>,
    started: u32,
    refusal: Refusal,
    /// The password of this attempt is one that has worked before.
    saved: bool,
}

impl Management {
    /// Back to no connection. An attempt that got no reason from its driver
    /// keeps the step at which it ended.
    fn down(&mut self) {
        let step = match self.state {
            WifiState::Associating { .. } => Refusal::Association,
            WifiState::Authenticating { .. } => Refusal::Interrupted,
            _ => Refusal::None,
        };
        if self.refusal == Refusal::None {
            self.refusal = step;
        }
        self.state = WifiState::Disconnected;
    }
}

static MGMT: Spinlock<Management> = Spinlock::new(Management {
    radio: None,
    generation: 0,
    state: WifiState::Disconnected,
    results: Vec::new(),
    started: 0,
    refusal: Refusal::None,
    saved: false,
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
        // It says nothing about the next driver of the card.
        m.refusal = Refusal::None;
        m.saved = false;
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
            // A card with three bands needs up to twelve seconds.
            WifiState::Scanning => 15,
            WifiState::Associating { .. } | WifiState::Authenticating { .. } => 30,
            _ => return m,
        };
        let elapsed = crate::arch::hal::timer_current_ticks().wrapping_sub(m.started);
        if u64::from(elapsed) < timeout * crate::arch::hal::timer_frequency_hz() {
            return m;
        }
        let (radio, id) = (m.radio, m.generation);
        // What a scan found until now stays valid.
        m.down();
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
    record_bss(id, frame, rssi, channel, false);
}

/// For drivers that must join on the exact frequency of a cached frame.
/// An adjacent-channel report must not displace a usable observation.
pub(crate) fn report_on_channel(id: u64, frame: &[u8], rssi: i8, channel: u8) -> bool {
    record_bss(id, frame, rssi, channel, true)
}

fn record_bss(id: u64, frame: &[u8], rssi: i8, channel: u8, exact: bool) -> bool {
    if frame.len() < 36
        || !matches!(frame[0], 0x80 | 0x50)
        || frame[10..16] != frame[16..22]
        || frame[16] & 1 != 0
        || frame[16..22] == [0; 6]
    {
        return false;
    }
    let Some(ie) = Beacon::parse(u16::from_le_bytes([frame[34], frame[35]]), &frame[36..]) else {
        return false;
    };
    if exact && ie.channel.is_some_and(|advertised| advertised != channel) {
        return false;
    }
    let Some(name) = ie.ssid else { return false };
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
        return false;
    }
    if let Some(old) = m.results.iter_mut().find(|r| r.bssid == bss.bssid) {
        if name.is_empty() && old.security == bss.security {
            bss.ssid = old.ssid;
            bss.ssid_len = old.ssid_len;
        }
        // A missing PHY report can reuse a measurement for the same
        // network only. Compare the resolved name, including its length.
        if bss.rssi == i8::MIN
            && old.channel == bss.channel
            && old.security == bss.security
            && old.ssid[..old.ssid_len] == bss.ssid[..bss.ssid_len]
        {
            bss.rssi = old.rssi;
        }
        *old = bss;
    } else if m.results.len() < SCAN_LIMIT {
        m.results.push(bss);
    } else {
        return false;
    }
    true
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

/// The original ABI only specifies an SSID and an optional password.
pub fn connect(ssid: &[u8], credential: &[u8]) -> bool {
    if !(1..=32).contains(&ssid.len()) {
        return false;
    }
    let security = if credential.is_empty() {
        WifiSecurity::Open
    } else {
        // The strongest network of that name decides what the password is for.
        current()
            .results
            .iter()
            .filter(|b| &b.ssid[..b.ssid_len] == ssid && b.security != WifiSecurity::Open)
            .max_by_key(|b| b.rssi)
            .map_or(WifiSecurity::Wpa2Personal, |b| b.security)
    };
    join(ssid, security, None, credential, false)
}

pub fn supports(security: WifiSecurity) -> bool {
    let radio = current().radio;
    radio.is_some_and(|r| r.supports(security))
}

/// Bind a UI selection to the observed AP, including its authentication mode.
pub fn join(ssid: &[u8], security: WifiSecurity, peer: Option<[u8; 6]>, credential: &[u8], saved: bool) -> bool {
    if !(1..=32).contains(&ssid.len()) || !security.accepts(credential) {
        return false;
    }
    let (radio, generation, bss) = {
        let mut m = current();
        let Some(radio) = m.radio else { return false };
        if !matches!(m.state, WifiState::Disconnected) {
            return false;
        }
        // The reason of an earlier attempt says nothing about this one.
        m.refusal = Refusal::None;
        m.saved = saved;
        let matches = m
            .results
            .iter()
            .filter(|b| &b.ssid[..b.ssid_len] == ssid && peer.is_none_or(|p| p == b.bssid));
        if matches.clone().any(|b| b.security != security) {
            m.refusal = Refusal::Protection;
            return false;
        }
        let Some(bss) = matches.max_by_key(|b| b.rssi).cloned() else {
            m.refusal = Refusal::Name;
            return false;
        };
        (radio, m.generation, bss)
    };
    if !radio.supports(security) {
        let mut m = current();
        if m.generation == generation && matches!(m.state, WifiState::Disconnected) {
            m.refusal = Refusal::Unsupported;
        }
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

/// A successful association alone is insufficient. For a protected BSS the
/// driver's key installation and replay enforcement must be active. For an
/// explicitly open BSS the station's unprotected data path must be ready.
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
        m.down();
    }
}

/// A driver knows why the attempt `id` cannot succeed. `link_down` follows.
pub fn refuse(id: u64, why: Refusal) {
    let mut m = current();
    if id == m.generation {
        m.refusal = why;
    }
}

/// The access point did not accept the key of this attempt. `link_down` follows.
pub fn key_rejected(id: u64) {
    let mut m = current();
    if id == m.generation && matches!(m.state, WifiState::Authenticating { .. }) {
        m.refusal = Refusal::Handshake;
    }
}

/// Why the last attempt to join ended, `None` while it runs or after success
pub fn refusal() -> Refusal {
    current().refusal
}

/// Whether that attempt used a saved password
pub fn saved() -> bool {
    current().saved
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
    channel: u8,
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

    // Capability Information: ESS(bit0) | Privacy(bit4), and in 2.4 GHz
    // also ShortPreamble(bit5) | ShortSlotTime(bit10)
    let ofdm_only = channel > 14;
    let mut caps = if security_ies.is_empty() { 1u16 } else { 0x11 };
    if !ofdm_only {
        caps |= 0x0420;
    }
    frame.extend_from_slice(&caps.to_le_bytes());

    // Listen Interval: 10 TBTT
    frame.push(0x0A);
    frame.push(0x00);

    // SSID element
    frame.push(0x00); // Element ID: SSID
    frame.push(ssid_len as u8); // Length
    frame.extend_from_slice(ssid);

    // 5 GHz has no CCK rates, an AP may reject a request that lists them.
    frame.extend_from_slice(if ofdm_only {
        &[1, 8, 0x8c, 18, 0x98, 36, 0xb0, 72, 96, 108][..]
    } else {
        &[1, 8, 0x82, 0x84, 0x8b, 0x96, 12, 18, 24, 36, 50, 4, 48, 72, 96, 108]
    });

    frame.extend_from_slice(security_ies);
    Some(frame)
}

/// Open infrastructure association and frame conversion shared by SoftMAC
/// drivers. The radio remains responsible for channel selection, regulatory
/// policy, MAC control tables, and submission of complete 802.11 MPDUs.
pub(crate) mod open_station {
    use super::{build_assoc_request, build_auth_request, BssInfo, WifiSecurity};
    use alloc::vec::Vec;

    const SNAP: [u8; 6] = [0xaa, 0xaa, 0x03, 0, 0, 0];

    pub enum Event {
        Associate(Vec<u8>),
        Associated(u16),
        Lost,
        Ignore,
    }

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Phase {
        Authenticating,
        Associating,
        Associated,
        Closed,
    }

    pub struct Station {
        mac: [u8; 6],
        bss: BssInfo,
        phase: Phase,
        sequence: u16,
        received: [Option<u16>; 17],
    }

    impl Station {
        pub fn start(mac: [u8; 6], bss: BssInfo) -> Option<(Self, [u8; 30])> {
            if mac == [0; 6]
                || mac[0] & 1 != 0
                || bss.bssid == [0; 6]
                || bss.bssid == mac
                || bss.bssid[0] & 1 != 0
                || bss.security != WifiSecurity::Open
                || !(1..=32).contains(&bss.ssid_len)
                || !libwifi::client_channel(bss.channel)
            {
                return None;
            }
            let auth = build_auth_request(&bss.bssid, &mac, 0);
            Some((
                Self {
                    mac,
                    bss,
                    phase: Phase::Authenticating,
                    sequence: 1,
                    received: [None; 17],
                },
                auth,
            ))
        }

        fn next_sequence(&mut self) -> [u8; 2] {
            let seq = self.sequence;
            self.sequence = (seq + 1) & 0xfff;
            (seq << 4).to_le_bytes()
        }

        pub fn receive_management(&mut self, frame: &[u8]) -> Event {
            // Only an unfragmented, unprotected management response from the
            // selected AP addressed to this station may advance the exchange.
            if self.phase == Phase::Closed
                || frame.len() < 24
                || frame[1] & 0xc7 != 0
                || frame[22] & 15 != 0
                || frame[4..10] != self.mac
                || frame[10..16] != self.bss.bssid
                || frame[16..22] != self.bss.bssid
            {
                return Event::Ignore;
            }
            match (self.phase, frame[0]) {
                (Phase::Authenticating, 0xb0) if frame.len() >= 30 => {
                    // Open System transaction two only.
                    if frame[24..28] != [0, 0, 2, 0] {
                        return Event::Ignore;
                    }
                    if frame[28..30] != [0, 0] {
                        self.phase = Phase::Closed;
                        return Event::Lost;
                    }
                    let seq = self.sequence;
                    self.next_sequence();
                    let request = build_assoc_request(
                        &self.bss.bssid,
                        &self.mac,
                        &self.bss.ssid[..self.bss.ssid_len],
                        &[],
                        self.bss.channel,
                        seq,
                    );
                    if let Some(request) = request {
                        self.phase = Phase::Associating;
                        Event::Associate(request)
                    } else {
                        self.phase = Phase::Closed;
                        Event::Lost
                    }
                }
                (Phase::Associating, 0x10) if frame.len() >= 30 => {
                    let caps = u16::from_le_bytes([frame[24], frame[25]]);
                    let aid = u16::from_le_bytes([frame[28], frame[29]]) & 0x3fff;
                    // Never authorize an unexpectedly protected association.
                    if caps & 0x10 != 0 || frame[26..28] != [0, 0] || !(1..=2007).contains(&aid) {
                        self.phase = Phase::Closed;
                        return Event::Lost;
                    }
                    self.phase = Phase::Associated;
                    Event::Associated(aid)
                }
                (_, 0xa0 | 0xc0) if frame.len() >= 26 => {
                    self.phase = Phase::Closed;
                    Event::Lost
                }
                _ => Event::Ignore,
            }
        }

        /// Construct an infrastructure data MPDU (host supplies no FCS).
        pub fn transmit(&mut self, ethernet: &[u8]) -> Option<Vec<u8>> {
            if self.phase != Phase::Associated
                || !(14..=1514).contains(&ethernet.len())
                || ethernet[6..12] != self.mac
                || u16::from_be_bytes([ethernet[12], ethernet[13]]) < 0x0600
            {
                return None;
            }
            let mut frame = Vec::with_capacity(24 + 8 + ethernet.len() - 14);
            frame.extend_from_slice(&[0x08, 0x01, 0, 0]); // Data, To DS
            frame.extend_from_slice(&self.bss.bssid);
            frame.extend_from_slice(&self.mac);
            frame.extend_from_slice(&ethernet[..6]); // DA
            frame.extend_from_slice(&self.next_sequence());
            frame.extend_from_slice(&SNAP);
            frame.extend_from_slice(&ethernet[12..]);
            Some(frame)
        }

        /// Convert valid direct or multicast downlink data MPDUs. The
        /// transport must already have checked CRC and removed any FCS.
        pub fn receive_data(&mut self, frame: &[u8]) -> Option<Vec<u8>> {
            if self.phase != Phase::Associated || frame.len() < 32
                || !matches!(frame[0], 0x08 | 0x88)
                || frame[1] & 0xc7 != 0x02 // FromDS, no fragments/protection/order
                || frame[22] & 15 != 0
                || frame[10..16] != self.bss.bssid
                || (frame[4..10] != self.mac && frame[4] & 1 == 0)
                || frame[16] & 1 != 0
            {
                return None;
            }
            let header = if frame[0] == 0x88 {
                if frame[24] & 0x80 != 0 {
                    return None;
                } // A-MSDU needs deaggregation
                26
            } else {
                24
            };
            let payload = frame.get(header..)?;
            if !(8..=1508).contains(&payload.len())
                || payload[..6] != SNAP
                || u16::from_be_bytes([payload[6], payload[7]]) < 0x0600
            {
                return None;
            }
            let tid = if header == 26 {
                usize::from(frame[24] & 15)
            } else {
                16
            };
            let sequence = u16::from_le_bytes([frame[22], frame[23]]) >> 4;
            if frame[1] & 8 != 0 && self.received[tid] == Some(sequence) {
                return None;
            }
            self.received[tid] = Some(sequence);
            let mut ethernet = Vec::with_capacity(12 + payload.len() - 6);
            ethernet.extend_from_slice(&frame[4..10]);
            ethernet.extend_from_slice(&frame[16..22]);
            ethernet.extend_from_slice(&payload[6..]);
            Some(ethernet)
        }
    }
    #[cfg(test)]
    mod tests {
        use super::*;
        const STA: [u8; 6] = [2, 1, 2, 3, 4, 5];
        const AP: [u8; 6] = [2, 6, 7, 8, 9, 10];

        fn begin() -> Station {
            let mut ssid = [0; 32];
            ssid[..3].copy_from_slice(b"net");
            let (station, request) = Station::start(
                STA,
                BssInfo {
                    bssid: AP,
                    ssid,
                    ssid_len: 3,
                    channel: 6,
                    rssi: -30,
                    security: WifiSecurity::Open,
                },
            )
            .unwrap();
            assert_eq!(&request[24..], &[0, 0, 1, 0, 0, 0]);
            station
        }

        fn response(subtype: u8, body: &[u8]) -> Vec<u8> {
            let mut frame = alloc::vec![0; 24];
            frame[0] = subtype;
            frame[4..10].copy_from_slice(&STA);
            frame[10..16].copy_from_slice(&AP);
            frame[16..22].copy_from_slice(&AP);
            frame.extend_from_slice(body);
            frame
        }

        #[test]
        fn rejects_wrong_peer_and_protected_association() {
            let mut station = begin();
            let mut auth = response(0xb0, &[0, 0, 2, 0, 0, 0]);
            auth[10] ^= 2;
            assert!(matches!(station.receive_management(&auth), Event::Ignore));
            auth[10] ^= 2;
            assert!(matches!(
                station.receive_management(&auth),
                Event::Associate(_)
            ));
            let assoc = response(0x10, &[0x11, 0, 0, 0, 1, 0xc0]);
            assert!(matches!(station.receive_management(&assoc), Event::Lost));
        }

        #[test]
        fn ethernet_requires_open_association() {
            let mut station = begin();
            let mut ethernet = alloc::vec![0; 17];
            ethernet[..6].copy_from_slice(&AP);
            ethernet[6..12].copy_from_slice(&STA);
            ethernet[12..].copy_from_slice(&[8, 0, 1, 2, 3]);
            assert!(station.transmit(&ethernet).is_none());
            let auth = response(0xb0, &[0, 0, 2, 0, 0, 0]);
            assert!(matches!(
                station.receive_management(&auth),
                Event::Associate(_)
            ));
            let assoc = response(0x10, &[1, 0, 0, 0, 1, 0xc0]);
            assert!(matches!(
                station.receive_management(&assoc),
                Event::Associated(1)
            ));
            let mut frame = station.transmit(&ethernet).unwrap();
            assert_eq!(frame[1], 1);
            assert_eq!(&frame[4..16], &[AP, STA].concat());
            assert_eq!(&frame[24..], &[0xaa, 0xaa, 3, 0, 0, 0, 8, 0, 1, 2, 3]);
            frame[1] = 2;
            frame[4..10].copy_from_slice(&STA);
            frame[10..16].copy_from_slice(&AP);
            frame[16..22].copy_from_slice(&AP);
            let received = station.receive_data(&frame).unwrap();
            assert_eq!(&received[..12], &[STA, AP].concat());
            assert_eq!(&received[12..], &ethernet[12..]);
            frame[1] |= 8;
            assert!(station.receive_data(&frame).is_none());
            frame[1] |= 0x40;
            assert!(station.receive_data(&frame).is_none());
            let disconnect = response(0xc0, &[1, 0]);
            assert!(matches!(
                station.receive_management(&disconnect),
                Event::Lost
            ));
            assert!(station.transmit(&ethernet).is_none());
        }
    }
}
