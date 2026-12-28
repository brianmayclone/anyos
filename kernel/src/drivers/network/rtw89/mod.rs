//! RTL8852BE PCI WLAN support.
//!
//! The firmware, board configuration and PCI transport stages are separate
//! from station control. A radio must not be attached to the network stack
//! until the MAC and both RF paths are ready and can exchange data frames.

mod efuse;
mod firmware;
mod pci;
mod rf;
mod rx_ring;
mod signal;

use crate::drivers::firmware::File;

const FIRMWARE: &str = "/System/Drivers/wifi/rtw8852b_fw-1.bin";
const FIRMWARE_LIMIT: usize = 4 * 1024 * 1024;

// Only static stage names and aggregate scan counters leave the driver.
static STATUS: Spinlock<(&str, u8, u32, u32)> = Spinlock::new(("", 0, 0, 0));

pub(crate) fn diagnostic() -> Option<alloc::string::String> {
    let (stage, channel, packets, beacons) = *STATUS.lock();
    if stage.is_empty() {
        return None;
    }
    let mut message = alloc::format!("RTL8852BE: {}", stage);
    if channel != 0 {
        use core::fmt::Write;
        let _ = write!(message, " (last channel {}, RX packets {}, beacons {})", channel, packets, beacons);
    }
    Some(message)
}

/// The radio is not registered as a device of the system.
pub(crate) fn owns(p: &crate::drivers::pci::PciDevice) -> bool {
    p.vendor_id == 0x10ec && p.device_id == 0xb852 && p.class_code == 2 && p.subclass == 0x80
}

static SERVED: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
/// This driver has set up the device, so no other one may have it before the
/// next start.
pub(crate) fn uses(p: &crate::drivers::pci::PciDevice) -> bool {
    owns(p) && SERVED.load(core::sync::atomic::Ordering::Acquire)
}

/// Bring up the firmware and digital MAC. RF transmission requires the
/// board-specific calibration and channel configuration to succeed first.
pub(crate) fn inspect_installed(acpi: Option<&crate::arch::x86::acpi::AcpiInfo>) {
    let Some(dev) = crate::drivers::pci::devices()
        .iter()
        .find(|p| owns(p))
        .cloned()
    else {
        return;
    };
    // Receiving only, this driver cannot join a network. Any other one is better.
    if super::selection::selected(&dev) || crate::drivers::nt::fits(&dev) {
        return;
    }
    let Some(image) = File::open(FIRMWARE).and_then(|f| f.contents(FIRMWARE_LIMIT)) else {
        STATUS.lock().0 = "firmware missing or unreadable, radio inactive";
        crate::serial_println!("RTL8852BE: firmware missing or unreadable, radio inactive");
        return;
    };
    if !firmware::verified(&image) {
        STATUS.lock().0 = "firmware digest mismatch, radio inactive";
        crate::serial_println!("RTL8852BE: firmware digest mismatch, radio inactive");
        return;
    }
    // Reject legacy files without a revision directory before touching BAR2.
    if image.first() != Some(&0xff) || !(0..16).any(|cut| firmware::parse(&image, cut).is_ok()) {
        STATUS.lock().0 = "invalid or unversioned firmware image, radio inactive";
        crate::serial_println!("RTL8852BE: invalid or unversioned firmware image, radio inactive");
        return;
    }
    SERVED.store(true, core::sync::atomic::Ordering::Release);
    let Some(mut transport) = pci::Transport::probe(&dev, acpi) else {
        STATUS.lock().0 = "PCI/DMA probe rejected";
        crate::serial_println!("RTL8852BE: PCI/DMA probe rejected");
        return;
    };
    match initialize_digital(&mut transport, &image) {
        Ok(board) => {
            crate::serial_println!("RTL8852BE: digital MAC diagnostic passed (RFE {}, channel plan {}); RF TX disabled", board.rfe_type, board.channel_plan);
            if !activate_receive_only(transport, board) {
                STATUS.lock().0 = "receive-only activation failed";
                crate::serial_println!("RTL8852BE: receive-only activation failed");
            }
        }
        Err(stage) => {
            STATUS.lock().0 = stage;
            crate::serial_println!("RTL8852BE: initialization failed at {}", stage);
        }
    }
    // Successful RX-only activation transfers the transport into its worker.
    // Failed initialization releases it through the DMA/power shutdown path.
}

fn initialize_digital(t: &mut pci::Transport, image: &[u8]) -> Result<efuse::Board, &'static str> {
    let cut = t.chip_cut().ok_or("silicon revision")?;
    firmware::parse(image, cut).map_err(|_| "firmware revision")?;
    if !t.power_on() {
        return Err("MAC power-on");
    }
    if !digital_rx_gate(t) {
        return Err("MAC TX/BB reset gate after power-on");
    }
    let board = efuse::read_board(t, cut).ok_or("factory OTP")?;
    if !t.setup_rings() {
        return Err("firmware DMA");
    }
    if !digital_rx_gate(t) {
        return Err("MAC TX/BB reset gate before WCPU start");
    }
    firmware::download(t, image, cut).map_err(|error| {
        crate::serial_println!("RTL8852BE: firmware download error {:?}", error);
        "WCPU start"
    })?;
    crate::serial_println!("RTL8852BE: WCPU reports firmware ready (cut {})", cut);
    if !digital_rx_gate(t) {
        return Err("MAC TX/BB reset gate after WCPU start");
    }
    if !t.enable_data() {
        firmware::stop(t);
        return Err("MAC DMA queues");
    }
    if !digital_rx_gate(t) {
        return Err("MAC TX/BB reset gate after data queue enable");
    }
    if !configure_cmac(t) {
        firmware::stop(t);
        return Err("CMAC initialization");
    }
    if !digital_rx_gate(t) {
        return Err("MAC TX/BB reset gate after CMAC initialization");
    }
    Ok(board)
}

/// Firmware startup and queue setup execute while both baseband resets
/// remain asserted, and neither MAC transmit function is enabled.
fn digital_rx_gate(t: &pci::Transport) -> bool {
    let bb = t.read8(2);
    bb != u8::MAX && bb & 3 == 0 && receive_only_verified(t)
}

/// 8852B CMAC0 configuration from AX mac.c in Linux v6.8.
/// The PHY remains disabled; these settings cannot start RF TX.
fn configure_cmac(t: &mut pci::Transport) -> bool {
    let enabled = t.read32(0xc000);
    if enabled == u32::MAX || !receive_only_verified(t) {
        return false;
    }
    // Scheduler pre-backoff and slot timing.
    t.update32(0xc33c, 0x7f, 0x47);
    t.update32(0xc3fc, 0, 1 << 1);
    t.update32(0xc340, 1 << 5, 0);
    t.update32(0xc338, 0x1f, 0x18);
    // Host frame filter with CRC checks and 23 x 512-byte maximum MPDU.
    t.write32(0xce20, 0x0317_44be);
    t.write16(0xce04, 0x006f);
    // NAV/CCA checks for triggered, SIFS and contention traffic.
    t.update32(0xc390, 0x8e1e_0100, 0x7121_00ff);
    t.update32(0xcc00, 7 << 19, 0);
    t.update32(0xcc04, (0x3f << 23) | 0xffff, 0x110a);
    t.update32(0xcc80, 0xff << 8, (1 << 26) | (3 << 16) | (0xc4 << 8));
    t.write8(0xce4a, t.read8(0xce4a) & !1);
    // TX FIFO thresholds, normal MAC operation and response rate selection.
    t.update32(0xcc20, 1, 0);
    t.update32(0xca00, 0x7f << 16, 6 << 16);
    t.update32(0xca1c, 0xff << 8, 0x77 << 8);
    t.update32(0xccb0, 0, 1 << 20);
    t.update32(0xcc08, 7 << 9, 2 << 10);
    // Reset block-ack CAM before configuring receive timing.
    t.update32(0xce3c, 3, 2);
    let mut reset_done = false;
    for _ in 0..1000 {
        if t.read8(0xce3c) & 3 == 0 {
            reset_done = true;
            break;
        }
        firmware::delay_us(1);
    }
    if !reset_done {
        return false;
    }
    t.write8(0xce3c, t.read8(0xce3c) | 4);
    t.write16(0xce02, (t.read16(0xce02) & !0xfff0) | 0x20f0);
    t.write8(0xce00, (t.read8(0xce00) & !0xf) | 1);
    // Single 20 MHz channel and OFDM/CCK response rates.
    t.update32(0xc088, 0xfff, 0);
    t.update32(0xc090, 0xf << 8, 3 << 8);
    t.update32(0xc624, 0xfffc_0000, (4 << 24) | (1 << 18) | (1 << 16));
    t.update32(0xc6e8, 0x7f, 0x3f);
    t.write8(0xc600, (t.read8(0xc600) & !0x1c) | 3);
    t.write8(0xc660, (t.read8(0xc660) & !0x30) | 0x10);
    t.write8(0xc804, t.read8(0xc804) & !0x3f);
    t.read32(0xce20) == 0x0317_44be
}

use crate::net::wifi::open_station;
use alloc::vec::Vec;

/// TXWD for one open nonaggregated 802.11 MPDU, using MAC ID 0 and the
/// software sequence number. PCI transport appends WP/address descriptors.
/// Layout from Linux rtw89 txrx.h and core.c (BSD-3-Clause).
fn transmit_mpdu(transport: &mut pci::Transport, frame: &[u8]) -> bool {
    if !(24..=1532).contains(&frame.len()) {
        return false;
    }
    let management = frame[0] & 0x0c == 0;
    let (channel, queue) = if management { (8, 0x12) } else { (0, 0) };
    let mut words = [0u32; 12];
    words[0] = (1 << 22) | (channel << 16) | (12 << 11);
    words[2] = (queue << 17) | frame.len() as u32;
    words[3] = u32::from(u16::from_le_bytes([frame[22], frame[23]]) >> 4);
    // Conservative fixed 1 Mbps rate for 2.4 GHz only.
    words[6] = (1 << 30) | (1 << 10);
    let mut descriptor = [0u8; 48];
    for (dst, word) in descriptor.chunks_exact_mut(4).zip(words) {
        dst.copy_from_slice(&word.to_le_bytes());
    }
    transport.tx_frame_raw(&descriptor, frame)
}

/// Stage an Ethernet packet on the open station's PCI data ring. Requires
/// the hardware MAC/PHY path and a completed open association.
fn transmit_ethernet(
    transport: &mut pci::Transport,
    station: &mut open_station::Station,
    ethernet: &[u8],
) -> bool {
    station
        .transmit(ethernet)
        .is_some_and(|frame| transmit_mpdu(transport, &frame))
}

/// The PCI layer supplies complete MPDUs without FCS. Only an associated
/// open station may decapsulate data for the kernel Ethernet stack.
fn receive_ethernet(
    station: &mut open_station::Station,
    packet: &pci::RxPacket,
) -> Option<Vec<u8>> {
    if packet.packet_type != 0 {
        return None;
    }
    station.receive_data(&packet.bytes)
}

use crate::net::wifi::{self, BssInfo, Radio};
use crate::sync::spinlock::Spinlock;
use alloc::{boxed::Box, collections::VecDeque};
use libwifi::WifiSecurity;

/// The platform must provide the operating region, permitted channels,
/// conducted SAR-adjusted caps and a verified KIP test-emission envelope
/// for each channel. Factory country alone cannot establish these values.
struct ValidatedRfPolicy {
    domain: usize,
    channels: u16,
    caps_half_dbm: [i8; 11],
    kip_envelope: u16,
}

impl ValidatedRfPolicy {
    fn cap(&self, board: &efuse::Board, channel: u8) -> Option<i8> {
        if !(1..=11).contains(&channel) || self.channels & self.kip_envelope & (1 << channel) == 0 {
            return None;
        }
        let cap = self.caps_half_dbm[usize::from(channel - 1)];
        rf::can_calibrate_tx(
            board,
            channel,
            self.domain,
            cap,
            self.kip_envelope & (1 << channel) != 0,
        )
        .then_some(cap)
    }
}

struct ReadyHardware {
    transport: pci::Transport,
    board: efuse::Board,
    sequence: u8,
    policy: ValidatedRfPolicy,
}

fn stop_mac_tx_rx(t: &mut pci::Transport) -> bool {
    t.write16(0xc348, 0);
    let rcr = t.read16(0xce00);
    if rcr == u16::MAX {
        return false;
    }
    t.write16(0xce00, rcr | (1 << 11));
    t.read16(0xc348) == 0 && t.read16(0xce00) & (1 << 11) != 0
}

fn enable_mac_rx(t: &mut pci::Transport) -> bool {
    let rcr = t.read16(0xce00);
    if rcr == u16::MAX {
        return false;
    }
    t.write16(0xce00, rcr & !(1 << 11));
    t.read16(0xce00) != u16::MAX && t.read16(0xce00) & (1 << 11) == 0
}

fn calibrate_channel(hw: &mut ReadyHardware, channel: u8) -> Option<rf::TxCalibration> {
    let cap = hw.policy.cap(&hw.board, channel)?;
    if !stop_mac_tx_rx(&mut hw.transport) || !receive_only_cmac(&mut hw.transport) {
        return None;
    }
    with_rfk_grant(&mut hw.transport, |t| {
        rf::calibrate_tx(
            t,
            &hw.board,
            channel,
            hw.policy.domain,
            cap,
            hw.policy.kip_envelope & (1 << channel) != 0,
        )
    })
}

/// Starting from the verified digital MAC, establish RF calibration and
/// hand the persistent transport to the radio worker. This entry point
/// requires a policy supplied by the platform's validated board profile.
fn activate_with_policy(
    mut transport: pci::Transport,
    board: efuse::Board,
    policy: ValidatedRfPolicy,
) -> bool {
    let Some(cut) = transport.chip_cut() else {
        return false;
    };
    let Some(channel) = (1..=11).find(|ch| policy.cap(&board, *ch).is_some()) else {
        return false;
    };
    if !stop_mac_tx_rx(&mut transport) {
        return false;
    }
    let mut sequence = 0;
    if with_rfk_grant(&mut transport, |t| {
        rf::initialize(t, &board, cut, &mut sequence)
    })
    .is_none()
    {
        return false;
    }
    let mut hw = ReadyHardware {
        transport,
        board,
        sequence,
        policy,
    };
    if calibrate_channel(&mut hw, channel).is_none() {
        shutdown_coex(&mut hw.transport);
        return false;
    }
    attach_ready(hw)
}

enum Request {
    Scan,
    Join(BssInfo),
}
struct Queues {
    generation: u64,
    ready: bool,
    online: bool,
    mac: [u8; 6],
    channels: u16,
    request: Option<Request>,
    tx: VecDeque<Vec<u8>>,
    rx: VecDeque<Vec<u8>>,
}
static QUEUES: Spinlock<Queues> = Spinlock::new(Queues {
    generation: 0,
    ready: false,
    online: false,
    mac: [0; 6],
    channels: 0,
    request: None,
    tx: VecDeque::new(),
    rx: VecDeque::new(),
});
static HARDWARE: Spinlock<Option<ReadyHardware>> = Spinlock::new(None);
struct Adapter(u8);
static ADAPTER: Adapter = Adapter(0);
struct EthernetAdapter;

/// The receive-only path exposes scan requests without a data interface.
struct PassiveAdapter(u8);
static PASSIVE_ADAPTER: PassiveAdapter = PassiveAdapter(0);
static PASSIVE_HARDWARE: Spinlock<Option<pci::Transport>> = Spinlock::new(None);

impl Radio for PassiveAdapter {
    fn scan(&self, generation: u64) -> bool {
        submit(generation, Request::Scan)
    }
    fn supports(&self, _security: WifiSecurity) -> bool {
        false
    }
    fn join(&self, _generation: u64, _bss: &BssInfo, _credential: &[u8]) -> bool {
        false
    }
    fn cancel(&self, generation: u64) {
        close(generation);
    }
}

const CMAC_TX_FUNCTIONS: u32 = (1 << 29) | (1 << 1);
const CMAC_RX_FUNCTIONS: u32 = (1 << 30) | (1 << 28) | 1;

fn receive_only_cmac(t: &mut pci::Transport) -> bool {
    let cmac = t.read32(0xc000);
    if cmac == u32::MAX {
        return false;
    }
    t.write16(0xc348, 0);
    // Disable both the CMAC transmit state machine and TMAC so unsolicited
    // automatic control frames cannot bypass the contention scheduler.
    t.write32(0xc000, cmac & !CMAC_TX_FUNCTIONS);
    receive_only_verified(t)
}

fn receive_only_verified(t: &pci::Transport) -> bool {
    receive_only_registers(t.read32(0xc000), t.read16(0xc348))
}

/// PMAC operates directly in the PHY and bypasses the MAC scheduler.
/// After baseband enable verify all three independent transmission gates.
fn phy_tx_disabled(t: &pci::Transport) -> bool {
    // Single-channel RTL8852B uses PHY0; PHY1 offsets only exist in DBCC.
    let mode = t.read32(0x109c4);
    let control = t.read32(0x109c0);
    let grant = t.read32(0x10980);
    mode != u32::MAX
        && control != u32::MAX
        && grant != u32::MAX
        && mode & 0x11 == 0
        && control & 1 != 0
        && grant & 1 == 0
}

fn receive_only_registers(cmac: u32, scheduler: u16) -> bool {
    cmac != u32::MAX
        && cmac & CMAC_TX_FUNCTIONS == 0
        && cmac & CMAC_RX_FUNCTIONS == CMAC_RX_FUNCTIONS
        && scheduler == 0
}

fn passive_beacon(packet_type: u8, frame: &[u8]) -> bool {
    packet_type == 0 && frame.len() >= 36 && frame[0] == 0x80
}

/// Firmware, BB/RF receive calibration and the TX-disable gates must all
/// succeed before registering the scan-only radio. Address CAM is left
/// invalid after the digital MAC reset, and no Ethernet NIC is registered.
fn activate_receive_only(mut transport: pci::Transport, board: efuse::Board) -> bool {
    let Some(cut) = transport.chip_cut() else {
        return false;
    };
    if !stop_mac_tx_rx(&mut transport) || !receive_only_cmac(&mut transport) {
        return false;
    }
    let mut sequence = 0;
    if with_rfk_grant(&mut transport, |t| {
        rf::initialize(t, &board, cut, &mut sequence)?;
        (receive_only_verified(t) && phy_tx_disabled(t)).then_some(())
    })
    .is_none()
    {
        return false;
    }
    // Request just the PHY status, without optional MAC counters or PLCP
    // prefixes. A missing status must never suppress an otherwise valid AP.
    let fwd = transport.read32(0x9c18);
    if fwd != u32::MAX {
        transport.write32(0x9c18, (fwd & !3) | 1);
        transport.write32(0xce40, 1);
    }
    // Only accept passive scan frames. CAM remains reset and invalid.
    transport.write32(0xce20, 0x0317_000d);
    transport.write32(0xce24, 0);
    transport.write32(0xce28, 0x5555_5555);
    transport.write32(0xce2c, 0);
    if !receive_only_verified(&transport)
        || !phy_tx_disabled(&transport)
        || !wifi::attach(&PASSIVE_ADAPTER)
    {
        shutdown_coex(&mut transport);
        return false;
    }
    {
        let mut q = QUEUES.lock();
        q.ready = true;
        q.online = false;
        q.mac = board.mac;
        q.channels = 0;
    }
    STATUS.lock().0 = "firmware verified, passive scan only, TX disabled";
    *PASSIVE_HARDWARE.lock() = Some(transport);
    if crate::task::scheduler::spawn_worker(passive_worker, 50, "rtl8852be-rx") == 0 {
        QUEUES.lock().ready = false;
        if let Some(mut transport) = PASSIVE_HARDWARE.lock().take() {
            shutdown_coex(&mut transport);
        }
        wifi::detach(&PASSIVE_ADAPTER);
        return false;
    }
    crate::serial_println!(
        "RTL8852BE: receive-only radio active (passive scan, channels 1-11; transmission disabled)"
    );
    true
}

fn passive_scan(t: &mut pci::Transport, generation: u64) -> Result<(), &'static str> {
    let mut packets = 0u32;
    let mut beacons = 0u32;
    for channel in rf::passive::CHANNELS {
        if !current(generation) {
            break;
        }
        *STATUS.lock() = ("passive scan, TX disabled", channel, packets, beacons);
        if !bt_quiet(t)
            || !stop_mac_tx_rx(t)
            || !receive_only_verified(t)
            || !phy_tx_disabled(t)
            || with_rfk_grant(t, |t| {
                rf::set_passive_channel(t, channel)?;
                phy_tx_disabled(t).then_some(())
            })
            .is_none()
            || !receive_only_verified(t)
            || !phy_tx_disabled(t)
            // The previous channel may have delivered more descriptors
            // after the last poll. Do not assign those beacons to this dwell.
            || !t.discard_pending_rx()
            || !enable_mac_rx(t)
        {
            return Err("scan stopped during channel setup");
        }
        let mut pending: Option<pci::RxPacket> = None;
        let start = crate::arch::x86::pit::elapsed_100ns();
        while current(generation) && !elapsed(start, 120) {
            if !bt_quiet(t) || !receive_only_verified(t) || !phy_tx_disabled(t) {
                return Err("scan stopped by radio safety check");
            }
            for _ in 0..32 {
                let packet = match t.checked_rx_frame() {
                    Ok(Some(packet)) => packet,
                    Ok(None) => break,
                    Err(()) => return Err("scan failed, invalid DMA ring state"),
                };
                packets = packets.saturating_add(1);
                if let Some(beacon) = pending.take() {
                    let rssi = signal::dbm(&beacon.descriptor, &packet.descriptor, &packet.bytes);
                    wifi::report_bss(generation, &beacon.bytes, rssi.unwrap_or(i8::MIN), channel);
                }
                if passive_beacon(packet.packet_type, &packet.bytes) {
                    beacons = beacons.saturating_add(1);
                    pending = Some(packet);
                }
            }
            pause();
        }
        // Never carry a pending beacon across a retune.
        if let Some(beacon) = pending {
            wifi::report_bss(generation, &beacon.bytes, i8::MIN, channel);
        }
        *STATUS.lock() = ("passive scan only, TX disabled", channel, packets, beacons);
    }
    if !stop_mac_tx_rx(t) || !receive_only_verified(t) || !phy_tx_disabled(t) {
        return Err("scan stopped during receiver shutdown");
    }
    wifi::complete_scan(generation);
    Ok(())
}

#[cfg(test)]
mod passive_tests {
    use super::*;

    #[test]
    fn receive_only_gate_requires_rx_enabled_and_all_tx_disabled() {
        assert!(receive_only_registers(CMAC_RX_FUNCTIONS, 0));
        assert!(!receive_only_registers(0, 0));
        assert!(!receive_only_registers(u32::MAX, 0));
        assert!(!receive_only_registers(CMAC_RX_FUNCTIONS, 1));
        for bit in [1 << 29, 1 << 1] {
            assert!(!receive_only_registers(CMAC_RX_FUNCTIONS | bit, 0));
        }
    }

    #[test]
    fn passive_scan_accepts_only_complete_beacon_mpdus() {
        let mut frame = [0; 36];
        frame[0] = 0x80;
        assert!(passive_beacon(0, &frame));
        assert!(!passive_beacon(10, &frame));
        assert!(!passive_beacon(0, &frame[..35]));
        frame[0] = 0x50;
        assert!(!passive_beacon(0, &frame));
    }
}

extern "C" fn passive_worker() {
    let Some(mut t) = PASSIVE_HARDWARE.lock().take() else {
        crate::task::scheduler::exit_current(1);
        return;
    };
    let mut reason = "receive-only radio stopped";
    while QUEUES.lock().ready && bt_quiet(&t) && receive_only_verified(&t) && phy_tx_disabled(&t) {
        let (request, generation) = {
            let mut q = QUEUES.lock();
            (q.request.take(), q.generation)
        };
        match request {
            Some(Request::Scan) => {
                if let Err(stage) = passive_scan(&mut t, generation) {
                    reason = stage;
                    break;
                }
            }
            Some(Request::Join(_)) => break,
            None => {
                // Keep firmware event DMA flowing while no scan is requested.
                for _ in 0..32 {
                    if t.rx_frame().is_none() {
                        break;
                    }
                }
                pause();
            }
        }
    }
    shutdown_coex(&mut t);
    drop(t);
    {
        let mut q = QUEUES.lock();
        q.ready = false;
        q.request = None;
    }
    STATUS.lock().0 = reason;
    wifi::detach(&PASSIVE_ADAPTER);
    crate::serial_println!("RTL8852BE: receive-only radio stopped");
    crate::task::scheduler::exit_current(0);
}

impl Radio for Adapter {
    fn scan(&self, generation: u64) -> bool {
        submit(generation, Request::Scan)
    }
    fn supports(&self, security: WifiSecurity) -> bool {
        security == WifiSecurity::Open
    }
    fn join(&self, generation: u64, bss: &BssInfo, credential: &[u8]) -> bool {
        let allowed =
            (1..=11).contains(&bss.channel) && QUEUES.lock().channels & (1 << bss.channel) != 0;
        credential.is_empty()
            && self.supports(bss.security)
            && allowed
            && submit(generation, Request::Join(bss.clone()))
    }
    fn cancel(&self, generation: u64) {
        close(generation);
    }
}
fn submit(generation: u64, request: Request) -> bool {
    let mut q = QUEUES.lock();
    if !q.ready || q.request.is_some() || q.online {
        return false;
    }
    q.generation = generation;
    q.request = Some(request);
    q.tx.clear();
    q.rx.clear();
    true
}
fn close(generation: u64) {
    let mut q = QUEUES.lock();
    if q.generation == generation {
        q.generation = q.generation.wrapping_add(1);
        q.online = false;
        q.request = None;
        q.tx.clear();
        q.rx.clear();
    }
}
fn current(generation: u64) -> bool {
    let q = QUEUES.lock();
    q.ready && q.generation == generation
}
impl super::NetworkDriver for EthernetAdapter {
    fn name(&self) -> &str {
        "RTL8852BE"
    }
    fn transmit(&mut self, data: &[u8]) -> bool {
        let mut q = QUEUES.lock();
        if !q.online || q.tx.len() >= 64 || !(14..=1514).contains(&data.len()) {
            return false;
        }
        q.tx.push_back(data.to_vec());
        true
    }
    fn get_mac(&self) -> [u8; 6] {
        QUEUES.lock().mac
    }
    fn link_up(&self) -> bool {
        QUEUES.lock().online
    }
    fn poll_rx_into(&mut self, out: &mut Vec<Vec<u8>>) {
        let mut q = QUEUES.lock();
        if q.online {
            out.extend(q.rx.drain(..));
        }
    }
}
fn pause() {
    crate::task::scheduler::sleep_until(crate::arch::hal::timer_current_ticks().wrapping_add(1));
}
fn elapsed(start: u64, ms: u64) -> bool {
    crate::arch::x86::pit::elapsed_100ns().wrapping_sub(start) >= ms * 10_000
}
fn scan(hw: &mut ReadyHardware, generation: u64) -> bool {
    // For scanning, accept valid beacon/probe responses from every BSSID.
    hw.transport.write32(0xce20, 0x0317_000d);
    for channel in 1..=11 {
        if !current(generation) {
            break;
        }
        if hw.policy.cap(&hw.board, channel).is_none() {
            continue;
        }
        if !bt_quiet(&hw.transport)
            || !stop_mac_tx_rx(&mut hw.transport)
            || !receive_only_cmac(&mut hw.transport)
            || with_rfk_grant(&mut hw.transport, |t| rf::set_passive_channel(t, channel)).is_none()
            || !receive_only_verified(&hw.transport)
            || !phy_tx_disabled(&hw.transport)
            || !enable_mac_rx(&mut hw.transport)
        {
            return false;
        }
        let start = crate::arch::x86::pit::elapsed_100ns();
        while current(generation) && !elapsed(start, 120) {
            if !bt_quiet(&hw.transport) {
                return false;
            }
            for _ in 0..32 {
                let Some(packet) = hw.transport.rx_frame() else {
                    break;
                };
                if packet.packet_type == 0 {
                    wifi::report_bss(generation, &packet.bytes, i8::MIN, channel);
                }
            }
            pause();
        }
    }
    hw.transport.write32(0xce20, 0x0317_44be);
    if !stop_mac_tx_rx(&mut hw.transport) {
        return false;
    }
    wifi::complete_scan(generation);
    true
}
fn serve_station(hw: &mut ReadyHardware, generation: u64, bss: BssInfo) -> bool {
    let Some((mut station, auth)) = open_station::Station::start(hw.board.mac, bss.clone()) else {
        return true;
    };
    let Some(mut calibration) = calibrate_channel(hw, bss.channel) else {
        return false;
    };
    let t = &mut hw.transport;
    let seq = &mut hw.sequence;
    if !firmware::station_cam(t, seq, hw.board.mac, bss.bssid, None, true) {
        return false;
    }
    if !bt_quiet(t) || !phy_tx_disabled(t) || !enable_mac_rx(t) {
        return false;
    }
    // The channel calibration and regulatory envelope have succeeded. Only
    // this conditional station path may enable the transmit MAC functions.
    t.update32(0xc000, 0, CMAC_TX_FUNCTIONS);
    let cmac = t.read32(0xc000);
    if cmac == u32::MAX || cmac & CMAC_TX_FUNCTIONS != CMAC_TX_FUNCTIONS {
        return false;
    }
    // Only management and BE queue 0 are used by this station implementation.
    t.write16(0xc348, 0x0101);
    if t.read16(0xc348) != 0x0101 {
        return false;
    }
    let start = crate::arch::x86::pit::elapsed_100ns();
    let mut last_track = start;
    {
        let q = QUEUES.lock();
        if q.generation != generation {
            return true;
        }
        if !transmit_mpdu(t, &auth) {
            return false;
        }
    }
    let mut connected = false;
    while current(generation) {
        if !bt_quiet(t) {
            return false;
        }
        if elapsed(last_track, 2000) {
            if calibration.track(t, bss.channel).is_none() {
                return false;
            }
            last_track = crate::arch::x86::pit::elapsed_100ns();
        }
        if !connected && elapsed(start, 5000) {
            break;
        }
        for _ in 0..32 {
            let Some(packet) = t.rx_frame() else {
                break;
            };
            if packet.packet_type != 0 {
                continue;
            }
            match station.receive_management(&packet.bytes) {
                open_station::Event::Associate(frame) => {
                    let q = QUEUES.lock();
                    if q.generation != generation {
                        return true;
                    }
                    if !transmit_mpdu(t, &frame) {
                        return false;
                    }
                }
                open_station::Event::Associated(aid) => {
                    if !firmware::station_cam(t, seq, hw.board.mac, bss.bssid, Some(aid), true)
                        || !firmware::station_join(t, seq, true)
                    {
                        return false;
                    }
                    {
                        let mut q = QUEUES.lock();
                        if q.generation != generation {
                            break;
                        }
                        q.online = true;
                    }
                    while current(generation) && !super::select_wifi_primary(true) {
                        pause();
                    }
                    if current(generation) {
                        wifi::associated(generation, bss.bssid);
                        wifi::port_authorized(generation, bss.bssid, WifiSecurity::Open);
                        connected = true;
                    }
                }
                open_station::Event::Lost => return true,
                open_station::Event::Ignore => {
                    if connected {
                        if let Some(frame) = receive_ethernet(&mut station, &packet) {
                            let mut q = QUEUES.lock();
                            if q.generation == generation && q.online && q.rx.len() < 64 {
                                q.rx.push_back(frame);
                            }
                        }
                    }
                }
            }
        }
        if connected {
            for _ in 0..16 {
                let mut q = QUEUES.lock();
                if q.generation != generation || !q.online {
                    break;
                }
                let Some(frame) = q.tx.pop_front() else {
                    break;
                };
                if !transmit_ethernet(t, &mut station, &frame) {
                    break;
                }
            }
        }
        pause();
    }
    true
}

extern "C" fn worker() {
    let Some(mut hw) = HARDWARE.lock().take() else {
        crate::task::scheduler::exit_current(1);
        return;
    };
    while QUEUES.lock().ready {
        if !bt_quiet(&hw.transport) {
            break;
        }
        let (request, generation) = {
            let mut q = QUEUES.lock();
            (q.request.take(), q.generation)
        };
        match request {
            Some(Request::Scan) => {
                if !scan(&mut hw, generation) {
                    break;
                }
            }
            Some(Request::Join(bss)) => {
                let peer = bss.bssid;
                let ok = serve_station(&mut hw, generation, bss);
                let stopped =
                    stop_mac_tx_rx(&mut hw.transport) && receive_only_cmac(&mut hw.transport);
                close(generation);
                if !ok || !stopped {
                    break;
                }
                while !super::select_wifi_primary(false) {
                    pause();
                }
                wifi::link_down(generation);
                // Any failed H2C acknowledgement requires a complete firmware restart.
                if !firmware::station_join(&mut hw.transport, &mut hw.sequence, false)
                    || !firmware::station_cam(
                        &mut hw.transport,
                        &mut hw.sequence,
                        hw.board.mac,
                        peer,
                        None,
                        false,
                    )
                {
                    break;
                }
            }
            None => pause(),
        }
    }
    {
        let mut q = QUEUES.lock();
        q.ready = false;
        q.online = false;
        q.request = None;
        q.rx.clear();
        q.tx.clear();
    }
    shutdown_coex(&mut hw.transport);
    drop(hw);
    while !super::select_wifi_primary(false) {
        pause();
    }
    wifi::detach(&ADAPTER);
    super::unregister_wifi("RTL8852BE");
    crate::task::scheduler::exit_current(0);
}

/// Only reachable from a future successful RF startup with calibrated and
/// regulatory-valid transmission on every channel in `channels`.
fn attach_ready(mut hw: ReadyHardware) -> bool {
    if hw.policy.channels & hw.policy.kip_envelope & 0x0ffe == 0
        || hw.board.mac == [0; 6]
        || hw.board.mac[0] & 1 != 0
    {
        shutdown_coex(&mut hw.transport);
        return false;
    }
    if !firmware::station_role(&mut hw.transport, &mut hw.sequence, true)
        || !firmware::station_cctl(&mut hw.transport, &mut hw.sequence)
    {
        shutdown_coex(&mut hw.transport);
        return false;
    }
    if !wifi::attach(&ADAPTER) {
        shutdown_coex(&mut hw.transport);
        return false;
    }
    if !super::try_register_wifi(Box::new(EthernetAdapter)) {
        wifi::detach(&ADAPTER);
        shutdown_coex(&mut hw.transport);
        return false;
    }
    {
        let mut q = QUEUES.lock();
        q.mac = hw.board.mac;
        q.channels = (1..=11)
            .filter(|ch| hw.policy.cap(&hw.board, *ch).is_some())
            .fold(0, |mask, ch| mask | (1 << ch));
        q.ready = true;
    }
    *HARDWARE.lock() = Some(hw);
    if crate::task::scheduler::spawn_worker(worker, 50, "rtl8852be") == 0 {
        QUEUES.lock().ready = false;
        if let Some(mut hw) = HARDWARE.lock().take() {
            shutdown_coex(&mut hw.transport);
        }
        wifi::detach(&ADAPTER);
        super::unregister_wifi("RTL8852BE");
        return false;
    }
    true
}
// 8852B uses the LTE indirect register window (not the later GNT_SW_CTRL
// layout). References: Linux v6.8 rtw89/mac.c and coex.c.
const SCOREBOARD: u32 = 0xac;
const BT_BUSY: u32 = (1 << 1) | (1 << 5) | (1 << 6) | (1 << 16);
const WL_RFK_ACTIVE: u32 = (1 << 0) | (1 << 1) | (1 << 11);
const LTE_CONTROL: u32 = 0xdaf0;
const LTE_WRITE: u32 = 0xdaf4;
const LTE_READ: u32 = 0xdaf8;
const GRANT_REGISTER: u32 = 0x38;
const GRANT_MASK: u32 = 0xff00_ff00;
const GRANT_WL_ONLY: u32 = 0x7700_7700;
const CONTROL_PATH: u32 = 0x73;
const BT_PLT: u32 = 0xc67c;
const BT_PLT_ENABLE: u16 = 1 << 8;

fn lte_ready(t: &pci::Transport) -> bool {
    for _ in 0..1000 {
        let value = t.read8(LTE_CONTROL + 3);
        if value == u8::MAX {
            return false;
        }
        if value & (1 << 5) != 0 {
            return true;
        }
        firmware::delay_us(50);
    }
    false
}
fn read_lte_grants(t: &mut pci::Transport) -> Option<u32> {
    if !lte_ready(t) {
        return None;
    }
    t.write32(LTE_CONTROL, 0x800f_0000 | GRANT_REGISTER);
    if !lte_ready(t) {
        return None;
    }
    let value = t.read32(LTE_READ);
    (value != u32::MAX).then_some(value)
}
fn write_lte_grants(t: &mut pci::Transport, value: u32) -> bool {
    if !lte_ready(t) {
        return false;
    }
    t.write32(LTE_WRITE, value);
    t.write32(LTE_CONTROL, 0xc00f_0000 | GRANT_REGISTER);
    read_lte_grants(t) == Some(value)
}
fn bt_quiet(t: &pci::Transport) -> bool {
    let scoreboard = t.read32(SCOREBOARD);
    scoreboard != u32::MAX && scoreboard & BT_BUSY == 0
}
fn write_scoreboard(t: &mut pci::Transport, driver: u32) -> bool {
    let old = t.read32(SCOREBOARD);
    if old == u32::MAX {
        return false;
    }
    // Read side is BT-owned. Never mirror its low bits into WL's
    // scoreboard. Keep FW-owned bits and toggle the driver notification.
    let fw = old & 0x7e00_0000;
    t.write32(
        SCOREBOARD,
        fw | (1 << 31) | (1 << 24) | (driver & 0x00ff_ffff),
    );
    firmware::delay_us(1000);
    t.read32(SCOREBOARD) != u32::MAX
}

/// Clear WLAN-owned coexistence notification while MMIO is live, then
/// perform the terminal transport shutdown. The cached shutdown state
/// prevents any later attempt to touch an already powered-off BAR.
fn shutdown_coex(t: &mut pci::Transport) {
    if !t.is_shutdown() {
        write_scoreboard(t, 0);
    }
    t.shutdown_radio();
}
struct GrantState {
    grant: u32,
    path: u8,
    plt: u16,
}
fn release_grant(t: &mut pci::Transport, previous: GrantState) -> bool {
    if t.read32(0xc000) == u32::MAX || t.read32(SCOREBOARD) == u32::MAX {
        return false;
    }
    // Shut off normal MAC scheduling before returning arbitration to BT.
    t.write16(0xc348, 0);
    let grant = write_lte_grants(t, previous.grant);
    t.write16(BT_PLT, previous.plt);
    t.write8(CONTROL_PATH, previous.path);
    let path = t.read8(CONTROL_PATH) == previous.path && t.read16(BT_PLT) == previous.plt;
    let notification = write_scoreboard(t, WL_RFK_ACTIVE & !(1 << 11));
    grant && path && notification
}

/// Scope transmitting RF calibrations to a hardware grant. Until the full
/// coexistence firmware policy is implemented, only a BT-off device is
/// eligible. The caller must still enforce its board-specific TX limits
/// and restore all RF test modes before returning from `calibrate`.
/// Failure rejects activation; transport shutdown is required afterwards.
fn with_rfk_grant<T>(
    t: &mut pci::Transport,
    calibrate: impl FnOnce(&mut pci::Transport) -> Option<T>,
) -> Option<T> {
    // RX packet processing must also be stopped at the MAC so the device
    // cannot generate an automatic ACK or block ACK during calibration.
    let rx = t.read16(0xce00);
    if t.read16(0xc348) != 0 || rx == u16::MAX || rx & (1 << 11) == 0 || !bt_quiet(t) {
        return None;
    }
    let previous = GrantState {
        grant: read_lte_grants(t)?,
        path: t.read8(CONTROL_PATH),
        plt: t.read16(BT_PLT),
    };
    if previous.path == u8::MAX || previous.plt == u16::MAX {
        return None;
    }
    let granted = write_scoreboard(t, WL_RFK_ACTIVE)
        && bt_quiet(t)
        && {
            t.write8(CONTROL_PATH, previous.path | 4);
            t.read8(CONTROL_PATH) == previous.path | 4
        }
        && write_lte_grants(t, (previous.grant & !GRANT_MASK) | GRANT_WL_ONLY)
        && {
            t.write16(BT_PLT, BT_PLT_ENABLE);
            t.read16(BT_PLT) == BT_PLT_ENABLE
        }
        && bt_quiet(t);
    let result = if granted { calibrate(t) } else { None };
    let still_quiet = bt_quiet(t);
    if result.is_none() || !still_quiet {
        // Keep exclusive arbitration while removing RF test signals. If
        // the RF stop itself is uncertain, terminate the radio without
        // restoring a BT grant over a possibly transmitting WLAN path.
        if rf::abort_calibration(t) {
            release_grant(t, previous);
        }
        shutdown_coex(t);
        return None;
    }
    let restored = release_grant(t, previous);
    if !restored {
        rf::abort_calibration(t);
        shutdown_coex(t);
        return None;
    }
    result
}
