//! VirtIO Network PCI driver.
//!
//! Provides Ethernet connectivity in QEMU/KVM VMs using the VirtIO modern
//! transport. Registers as a [`NetworkDriver`] for the kernel network stack.
//!
//! Uses interrupt-driven RX via the VirtIO ISR status register for low-latency
//! packet reception. Packets are processed directly in the IRQ handler and
//! fed into the TCP/IP stack.
//!
//! VirtIO device IDs:
//! - 0x1000 (transitional) / 0x1041 (modern) — virtio-net

mod burst;
mod link;

use alloc::boxed::Box;
use alloc::collections::VecDeque;
use alloc::vec::Vec;

use crate::drivers::pci::PciDevice;
use crate::drivers::virtio::virtqueue::VirtQueue;
use crate::drivers::virtio::{self, VirtioDevice, VIRTIO_F_VERSION_1};
use crate::memory::address::PhysAddr;
use crate::memory::physical;
use crate::memory::physmap;
use crate::sync::spinlock::Spinlock;

// ── Constants ────────────────────────────────────────────────────────────────

/// Number of RX buffers.
const NUM_BUFFERS: usize = 256;
/// Number of dedicated TX buffers kept in flight concurrently.
const NUM_TX_BUFFERS: usize = 128;
const DESC_MAP_SIZE: usize = NUM_BUFFERS;
const INVALID_BUFFER_SLOT: u16 = u16::MAX;
const MAX_PENDING_TX_FRAMES: usize = 1024;

/// Max Ethernet frame size + VirtIO net header.
const RX_BUF_SIZE: usize = 1526 + 12; // MTU 1500 + Ethernet overhead + virtio-net header

/// VirtIO net header size.
const VIRTIO_NET_HDR_SIZE: usize = 12;

/// Feature: device has given MAC address.
const VIRTIO_NET_F_MAC: u64 = 1 << 5;
const VIRTIO_NET_F_STATUS: u64 = 1 << 16;
/// The host completes checksums and cuts bursts of TCP over IPv4 and IPv6.
const BURSTS: u64 = 1 << 0 | 1 << 11 | 1 << 12;
static LINK: link::Link = link::Link::new();

// ── Driver State ─────────────────────────────────────────────────────────────

struct VirtioNet {
    /// On the PCI bus
    place: (u8, u8, u8),
    features: u64,
    vdev: VirtioDevice,
    receiveq: VirtQueue,
    transmitq: VirtQueue,
    mac: [u8; 6],
    rx_bufs_phys: [u64; NUM_BUFFERS],
    rx_bufs_virt: [u64; NUM_BUFFERS],
    rx_desc_to_slot: [u16; DESC_MAP_SIZE],
    tx_bufs_phys: [u64; NUM_TX_BUFFERS],
    tx_bufs_virt: [u64; NUM_TX_BUFFERS],
    tx_free_slots: VecDeque<u16>,
    tx_desc_to_slot: [u16; DESC_MAP_SIZE],
    /// A burst uses several buffers: the one after this.
    tx_next_slot: [u16; NUM_TX_BUFFERS],
    tx_in_flight: usize,
    pending_tx: VecDeque<Vec<u8>>,
    rx_queue: VecDeque<Vec<u8>>,
    rx_posted: usize,
}

// VirtioNet is only accessed under the STATE spinlock.
unsafe impl Send for VirtioNet {}

static STATE: Spinlock<Option<VirtioNet>> = Spinlock::new(None);

// ── Internal ─────────────────────────────────────────────────────────────────

impl VirtioNet {
    /// Reclaim completed TX descriptors so their buffers can be reused.
    fn reap_tx_completions(&mut self) {
        while let Some((id, _len)) = self.transmitq.poll_used() {
            let desc_idx = id as usize;
            if desc_idx < self.tx_desc_to_slot.len() {
                let mut slot = self.tx_desc_to_slot[desc_idx];
                self.tx_desc_to_slot[desc_idx] = INVALID_BUFFER_SLOT;
                while slot != INVALID_BUFFER_SLOT {
                    self.tx_free_slots.push_back(slot);
                    slot = core::mem::replace(&mut self.tx_next_slot[slot as usize], INVALID_BUFFER_SLOT);
                }
            }
            if self.tx_in_flight > 0 {
                self.tx_in_flight -= 1;
            }
        }
    }

    fn submit_tx_slot(&mut self, slot: usize, data: &[u8]) -> bool {
        let buf_phys = self.tx_bufs_phys[slot];
        let buf_virt = self.tx_bufs_virt[slot];

        // Write virtio-net header (all zeros = no offload) + frame to a dedicated TX buffer.
        unsafe {
            core::ptr::write_bytes(buf_virt as *mut u8, 0, VIRTIO_NET_HDR_SIZE);
            core::ptr::copy_nonoverlapping(
                data.as_ptr(),
                (buf_virt + VIRTIO_NET_HDR_SIZE as u64) as *mut u8,
                data.len(),
            );
        }

        let total_len = (VIRTIO_NET_HDR_SIZE + data.len()) as u32;
        let readable = [(buf_phys, total_len)];
        let desc_id = match self.transmitq.push(&readable, &[]) {
            Some(id) => id,
            None => return false,
        };

        if (desc_id as usize) >= self.tx_desc_to_slot.len() {
            return false;
        }

        self.tx_desc_to_slot[desc_id as usize] = slot as u16;
        self.tx_in_flight += 1;
        self.vdev.notify_queue(1);
        true
    }

    /// Reclaim completed TX descriptors and submit queued frames while space is available.
    fn pump_tx(&mut self) {
        self.reap_tx_completions();

        while let Some(frame) = self.pending_tx.pop_front() {
            let slot = match self.tx_free_slots.pop_front() {
                Some(slot) => slot as usize,
                None => {
                    self.pending_tx.push_front(frame);
                    break;
                }
            };

            if !self.submit_tx_slot(slot, &frame) {
                self.tx_free_slots.push_front(slot as u16);
                self.pending_tx.push_front(frame);
                break;
            }
        }
    }

    /// Post all RX buffers to the receive queue.
    fn post_rx_buffers(&mut self) {
        let mut posted = 0usize;
        while self.rx_posted < NUM_BUFFERS {
            let slot = self.rx_posted;
            let buf_phys = self.rx_bufs_phys[slot];
            let writable = [(buf_phys, RX_BUF_SIZE as u32)];
            let desc_id = match self.receiveq.push(&[], &writable) {
                Some(id) => id as usize,
                None => break,
            };
            if desc_id >= self.rx_desc_to_slot.len() {
                break;
            }
            self.rx_desc_to_slot[desc_id] = slot as u16;
            self.rx_posted += 1;
            posted += 1;
        }
        if posted > 0 {
            self.vdev.notify_queue(0);
        }
    }

    /// Poll the receive queue for completed packets.
    fn poll_rx(&mut self) {
        let mut reposted = 0usize;
        while let Some((id, len)) = self.receiveq.poll_used() {
            let bytes = len as usize;
            let desc_idx = id as usize;
            if desc_idx >= self.rx_desc_to_slot.len() {
                continue;
            }
            let slot = self.rx_desc_to_slot[desc_idx];
            if slot == INVALID_BUFFER_SLOT {
                continue;
            }
            self.rx_desc_to_slot[desc_idx] = INVALID_BUFFER_SLOT;
            let buf_idx = slot as usize;

            // Skip the virtio-net header, copy only the Ethernet frame.
            if bytes > VIRTIO_NET_HDR_SIZE && bytes <= RX_BUF_SIZE && buf_idx < NUM_BUFFERS {
                let frame_len = bytes - VIRTIO_NET_HDR_SIZE;
                let buf_virt = self.rx_bufs_virt[buf_idx];
                let mut packet = Vec::with_capacity(frame_len);
                unsafe {
                    packet.set_len(frame_len);
                    core::ptr::copy_nonoverlapping(
                        (buf_virt + VIRTIO_NET_HDR_SIZE as u64) as *const u8,
                        packet.as_mut_ptr(),
                        frame_len,
                    );
                }
                if self.rx_queue.len() < 2048 {
                    self.rx_queue.push_back(packet);
                }
            }

            // Re-post this buffer immediately so the device can reuse it.
            if buf_idx < NUM_BUFFERS {
                let buf_phys = self.rx_bufs_phys[buf_idx];
                let writable = [(buf_phys, RX_BUF_SIZE as u32)];
                if let Some(new_desc_id) = self.receiveq.push(&[], &writable) {
                    let new_desc_idx = new_desc_id as usize;
                    if new_desc_idx < self.rx_desc_to_slot.len() {
                        self.rx_desc_to_slot[new_desc_idx] = slot;
                    }
                    reposted += 1;
                }
            }
        }

        if reposted > 0 {
            self.vdev.notify_queue(0);
        }
    }
}

// ── Public API ──────────────────────────────────────────────────────────────

/// Transmit an Ethernet frame via VirtIO Net.
pub fn transmit(data: &[u8]) -> bool {
    let mut state = STATE.lock();
    let net = match state.as_mut() {
        Some(n) => n,
        None => return false,
    };

    if data.len() + VIRTIO_NET_HDR_SIZE > 4096 {
        return false;
    }

    net.pump_tx();

    if let Some(slot) = net.tx_free_slots.pop_front() {
        if net.submit_tx_slot(slot as usize, data) {
            return true;
        }
        net.tx_free_slots.push_front(slot);
    }

    if net.pending_tx.len() < MAX_PENDING_TX_FRAMES {
        net.pending_tx.push_back(data.to_vec());
        true
    } else {
        false
    }
}

/// Get MAC address.
pub fn get_mac() -> Option<[u8; 6]> {
    STATE.lock().as_ref().map(|n| n.mac)
}

/// Safe to query under the network locks.
pub fn is_link_up() -> bool {
    LINK.up()
}

pub(crate) fn refresh_link(now: u32, hz: u32) {
    // Whoever stops the device waits for this read. It must not be interrupted.
    let saved = crate::arch::hal::save_and_disable_interrupts();
    LINK.refresh(now, hz, virtio::mmio_read16);
    crate::arch::hal::restore_interrupt_state(saved);
}

/// Poll for received packets and feed them to the network stack.
pub fn poll_rx() {
    let mut state = STATE.lock();
    if let Some(net) = state.as_mut() {
        net.poll_rx();
        net.pump_tx();
    }
}

/// Dequeue a single received packet.
pub fn recv_packet() -> Option<Vec<u8>> {
    let mut state = STATE.lock();
    let net = state.as_mut()?;
    net.rx_queue.pop_front()
}

/// Drain all queued received packets with one lock acquisition.
pub fn recv_all_packets(out: &mut Vec<Vec<u8>>) {
    let mut state = STATE.lock();
    let net = match state.as_mut() {
        Some(n) => n,
        None => return,
    };
    while let Some(packet) = net.rx_queue.pop_front() {
        out.push(packet);
    }
}

/// Poll the used RX ring and drain queued packets in a single lock hold.
pub fn poll_rx_into(out: &mut Vec<Vec<u8>>) {
    let mut state = STATE.lock();
    let net = match state.as_mut() {
        Some(n) => n,
        None => return,
    };
    while let Some(packet) = net.rx_queue.pop_front() {
        out.push(packet);
    }
    net.poll_rx();
    net.pump_tx();
    while let Some(packet) = net.rx_queue.pop_front() {
        out.push(packet);
    }
}

// ── IRQ Handler ─────────────────────────────────────────────────────────────

/// ISR address for the VirtIO-Net device (set during probe).
static IRQ: core::sync::atomic::AtomicU8 = core::sync::atomic::AtomicU8::new(0);
static ISR_ADDR: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);

fn virtio_net_irq_handler(_irq: u8) {
    // Read and acknowledge the ISR status register.
    // Reading this register automatically clears the interrupt.
    let isr_addr = ISR_ADDR.load(core::sync::atomic::Ordering::Relaxed);
    if isr_addr == 0 {
        return;
    }
    let isr_status = virtio::mmio_read8(isr_addr);

    LINK.interrupt(isr_status);
    if isr_status & 1 == 0 {
        return; // No queue interrupt
    }
    if !super::serves("virtio-net") {
        return;
    }

    // Queue interrupt: drain received packets from the used ring.
    // Use try_lock to avoid deadlock if we're already holding the lock.
    let mut has_rx = false;
    if let Some(mut state) = STATE.try_lock() {
        if let Some(net) = state.as_mut() {
            net.poll_rx();
            net.pump_tx();
            has_rx = !net.rx_queue.is_empty();
        }
    }

    // Process received packets through the network stack outside the lock.
    // This feeds them into Ethernet → IP → TCP and wakes blocked threads.
    if has_rx {
        crate::net::poll_primary_rx();
    }
}

// ── Sleep ───────────────────────────────────────────────────────────────────

const FEATURES: u64 = VIRTIO_F_VERSION_1 | VIRTIO_NET_F_MAC | VIRTIO_NET_F_STATUS | BURSTS;

pub(crate) fn stop() -> bool {
    let Some(access) = LINK.access() else { return false };
    access.disable();
    if let Some(net) = STATE.lock().as_mut() {
        net.vdev.reset();
    }
    true
}
/// Frames that were under way are lost, as on any network.
pub(crate) fn start() {
    // stop disabled deferred reads before resetting the device.
    let Some(access) = LINK.access() else { return };
    let mut state = STATE.lock();
    let Some(net) = state.as_mut() else { return };
    let Ok(features) = net.vdev.init_device(FEATURES) else {
        crate::serial_println!("VirtIO Net: the device did not come back");
        return;
    };
    net.features = features;
    net.vdev.restart_queue(0, &mut net.receiveq);
    net.vdev.restart_queue(1, &mut net.transmitq);
    net.vdev.set_driver_ok();
    net.rx_desc_to_slot.fill(INVALID_BUFFER_SLOT);
    net.tx_desc_to_slot.fill(INVALID_BUFFER_SLOT);
    net.tx_next_slot.fill(INVALID_BUFFER_SLOT);
    net.tx_free_slots.clear();
    net.tx_free_slots.extend(0..NUM_TX_BUFFERS as u16);
    net.tx_in_flight = 0;
    net.rx_posted = 0;
    net.post_rx_buffers();
    let cfg = net.vdev.device_cfg;
    drop(state);
    access.configure(features & VIRTIO_NET_F_STATUS != 0, cfg, virtio::mmio_read16);
}

// ── NetworkDriver Trait ─────────────────────────────────────────────────────

pub struct VirtioNetDriver;

impl super::NetworkDriver for VirtioNetDriver {
    fn name(&self) -> &str {
        "VirtIO Net"
    }
    fn transmit(&mut self, data: &[u8]) -> bool {
        transmit(data)
    }
    fn cuts_bursts(&self) -> bool {
        STATE.lock().as_ref().is_some_and(VirtioNet::cuts_bursts)
    }
    fn transmit_burst(&mut self, headers: &[u8], payload: &[u8], mss: u16) -> bool {
        STATE.lock().as_mut().is_some_and(|net| net.transmit_burst(headers, payload, mss))
    }
    fn get_mac(&self) -> [u8; 6] {
        get_mac().unwrap_or([0; 6])
    }
    fn link_up(&self) -> bool {
        is_link_up()
    }
    fn poll_rx_into(&mut self, out: &mut Vec<Vec<u8>>) {
        poll_rx_into(out);
    }
    fn driver_name(&self) -> &str {
        "virtio-net"
    }
    fn place(&self) -> Option<(u8, u8, u8)> {
        STATE.lock().as_ref().map(|net| net.place)
    }
    fn retire(&mut self) -> bool {
        let Some(access) = LINK.access() else { return false };
        access.disable();
        // After the reset the device no longer reads or writes memory.
        let old = STATE.lock().take();
        let Some(net) = old else { return false };
        ISR_ADDR.store(0, core::sync::atomic::Ordering::Relaxed);
        net.vdev.reset();
        crate::arch::x86::irq::unregister_handler(IRQ.load(core::sync::atomic::Ordering::Relaxed), virtio_net_irq_handler);
        for page in net.rx_bufs_phys.iter().chain(&net.tx_bufs_phys) {
            physical::free_frame(PhysAddr::new(*page));
        }
        true
    }
}

// ── Probe Function ──────────────────────────────────────────────────────────

/// Probe and initialize a VirtIO Net device from the PCI bus.
pub fn probe(pci: &PciDevice) -> Option<Box<dyn crate::drivers::hal::Driver>> {
    crate::serial_verbose_println!(
        "VirtIO Net: probing PCI {:04x}:{:04x}",
        pci.vendor_id,
        pci.device_id
    );

    let access = LINK.access()?;
    if STATE.lock().is_some() { return None; }

    // 1. Find VirtIO PCI capabilities.
    let caps = virtio::find_capabilities(pci)?;

    // 2. Create device handle.
    let vdev = VirtioDevice::new(pci, &caps);

    // 3. Keep the ISR private until the queues are ready.
    let isr = vdev.isr_addr;

    // 4. Negotiate features.
    let negotiated = match vdev.init_device(FEATURES) {
        Ok(f) => f,
        Err(e) => {
            crate::serial_verbose_println!("VirtIO Net: init failed: {}", e);
            return None;
        }
    };

    // 5. Read MAC address from device config.
    let mac = if negotiated & VIRTIO_NET_F_MAC != 0 && vdev.device_cfg != 0 {
        let mut m = [0u8; 6];
        for i in 0..6 {
            m[i] = virtio::mmio_read8(vdev.device_cfg + i as u64);
        }
        m
    } else {
        // Generate a locally-administered MAC if device doesn't provide one.
        [0x52, 0x54, 0x00, 0x12, 0x34, 0x56]
    };

    crate::serial_verbose_println!(
        "VirtIO Net: MAC = {:02x}:{:02x}:{:02x}:{:02x}:{:02x}:{:02x}",
        mac[0],
        mac[1],
        mac[2],
        mac[3],
        mac[4],
        mac[5]
    );

    // 6. Set up virtqueues: receiveq (0) and transmitq (1).
    let mut receiveq = vdev.setup_queue(0)?;
    let mut transmitq = vdev.setup_queue(1)?;

    // 7. Enable interrupts on the RX queue.
    // This clears VIRTQ_AVAIL_F_NO_INTERRUPT so the device will raise
    // an interrupt when packets arrive, instead of requiring polling.
    receiveq.enable_interrupts();
    transmitq.enable_interrupts();

    // 8. Mark device ready.
    vdev.set_driver_ok();

    // 9. Allocate RX buffers (one page per buffer).
    let mut rx_bufs_phys = [0u64; NUM_BUFFERS];
    let mut rx_bufs_virt = [0u64; NUM_BUFFERS];
    for i in 0..NUM_BUFFERS {
        let phys = physical::alloc_contiguous(1)?.as_u64();
        let virt = physmap::phys_to_virt_or_identity(PhysAddr::new(phys)) as u64;
        unsafe {
            core::ptr::write_bytes(virt as *mut u8, 0, 4096);
        }
        rx_bufs_phys[i] = phys;
        rx_bufs_virt[i] = virt;
    }

    // 10. Allocate TX buffer (one page).
    let mut tx_bufs_phys = [0u64; NUM_TX_BUFFERS];
    let mut tx_bufs_virt = [0u64; NUM_TX_BUFFERS];
    for i in 0..NUM_TX_BUFFERS {
        let phys = physical::alloc_contiguous(1)?.as_u64();
        let virt = physmap::phys_to_virt_or_identity(PhysAddr::new(phys)) as u64;
        unsafe {
            core::ptr::write_bytes(virt as *mut u8, 0, 4096);
        }
        tx_bufs_phys[i] = phys;
        tx_bufs_virt[i] = virt;
    }

    // 11. Initialize state.
    let mut net = VirtioNet {
        place: (pci.bus, pci.device, pci.function),
        features: negotiated,
        vdev,
        receiveq,
        transmitq,
        mac,
        rx_bufs_phys,
        rx_bufs_virt,
        rx_desc_to_slot: [INVALID_BUFFER_SLOT; DESC_MAP_SIZE],
        tx_bufs_phys,
        tx_bufs_virt,
        tx_free_slots: (0..NUM_TX_BUFFERS as u16).collect(),
        tx_desc_to_slot: [INVALID_BUFFER_SLOT; DESC_MAP_SIZE],
        tx_next_slot: [INVALID_BUFFER_SLOT; NUM_TX_BUFFERS],
        tx_in_flight: 0,
        pending_tx: VecDeque::new(),
        rx_queue: VecDeque::new(),
        rx_posted: 0,
    };

    // Post initial RX buffers.
    net.post_rx_buffers();

    access.configure(negotiated & VIRTIO_NET_F_STATUS != 0, net.vdev.device_cfg, virtio::mmio_read16);
    *STATE.lock() = Some(net);
    ISR_ADDR.store(isr, core::sync::atomic::Ordering::Relaxed);

    // 12. Register IRQ handler for interrupt-driven RX.
    let irq = pci.interrupt_line;
    crate::serial_verbose_println!("VirtIO Net: IRQ = {}", irq);
    IRQ.store(irq, core::sync::atomic::Ordering::Relaxed);
    crate::arch::x86::irq::register_irq(irq, virtio_net_irq_handler);
    if crate::arch::x86::apic::is_initialized() {
        crate::arch::x86::ioapic::unmask_irq(irq);
    } else {
        crate::arch::x86::pic::unmask(irq);
    }

    drop(access);
    // Register with the network subsystem.
    super::register(Box::new(VirtioNetDriver));

    crate::serial_verbose_println!(
        "VirtIO Net: initialized (IRQ-driven RX, {} buffers)",
        NUM_BUFFERS
    );

    super::create_hal_driver("VirtIO Net")
}
