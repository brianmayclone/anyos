// SPDX-License-Identifier: MIT
//! QuZ TFH queues. API 77 uses SCD_QUEUE_CONFIG v3 and TX_CMD v9,
//! with dword byte counts. AX210 uses TX_CMD v10 with byte counts in bytes,
//! a free-running 16-bit write pointer and at least 128 slots. Intel Linux v6.8 iwlwifi
//! fw/api/{tx,txq,rs}.h, queue/tx.c, mvm/{sta,tx}.c.
use super::{scan::owned, Block, Bus, Result, CLOCK, GP, RF_ON, SLEEP};
use core::sync::atomic::{fence, Ordering};

// Two queue rings, two byte-count tables and a staging area with a fixed
// slot per frame in flight.
const STAGE: usize = 2048;
const IN_FLIGHT: u16 = 32;
pub(super) fn pages(gen3: bool) -> [usize; 5] {
    [if gen3 { 8 } else { 1 }, 16, 1, 1, STAGE * IN_FLIGHT as usize / 4096]
}

struct Region {
    address: u64,
    ptr: *mut u8,
}

pub(super) struct Buffers {
    ring: [Region; 2],
    bc: [Region; 2],
    packet: Region,
    gen3: bool,
}

impl Buffers {
    pub(super) fn from<B: Block>(blocks: &mut [B], gen3: bool) -> Result<Self> {
        let pages = pages(gen3);
        if blocks.len() != pages.len() {
            return Err("Intel WLAN missing TX buffers");
        }
        let mut region = |index: usize| -> Result<Region> {
            let b = &mut blocks[index];
            let address = b.address();
            let bytes = b.bytes();
            if bytes.len() != 4096 * pages[index] {
                return Err("Intel WLAN short TX allocation");
            }
            Ok(Region {
                address,
                ptr: bytes.as_mut_ptr(),
            })
        };
        Ok(Self {
            ring: [region(0)?, region(1)?],
            bc: [region(2)?, region(3)?],
            packet: region(4)?,
            gen3,
        })
    }

    fn slots(&self, data: bool) -> u16 {
        match (data, self.gen3) {
            (true, _) => 256,
            (false, true) => 128,
            (false, false) => 16,
        }
    }

    pub(super) fn request(&self, data: bool) -> [u8; 36] {
        let i = usize::from(data);
        let mut b = [0; 36];
        // Operation ADD is zero.
        b[4] = 1; // station mask, STA 0
        b[8] = if data { 0 } else { 15 }; // non-QoS / management
        b[16] = self.slots(data).trailing_zeros() as u8 - 3;
        b[20..28].copy_from_slice(&self.bc[i].address.to_le_bytes());
        b[28..36].copy_from_slice(&self.ring[i].address.to_le_bytes());
        b
    }
}

fn short(b: &[u8], i: usize) -> u16 {
    u16::from_le_bytes([b[i], b[i + 1]])
}
#[derive(Default)]
pub(super) struct Queues {
    id: [u16; 2],
    producer: [u16; 2],
    gen3: bool,
    consumer: [u16; 2],
    // Queue of all frames in flight. Management and data never overlap.
    pending: Option<usize>,
}
impl Queues {
    pub(super) fn assign(&mut self, data: bool, gen3: bool, reply: &[u8]) -> Result<()> {
        let i = usize::from(data);
        if reply.len() != 8
            || !(1..512).contains(&short(reply, 0))
            || !gen3 && short(reply, 4) >= 256
            || self.id[i] != 0
            || self.id[1 - i] == short(reply, 0)
            || data && self.id[0] == 0
        {
            return Err("Intel WLAN invalid firmware TX queue");
        }
        self.id[i] = short(reply, 0);
        self.producer[i] = short(reply, 4);
        self.consumer[i] = self.producer[i];
        self.gen3 = gen3;
        Ok(())
    }
    pub(super) fn busy(&self) -> bool {
        self.pending.is_some()
    }
    fn mask(&self) -> u16 {
        // The older scheduler counts modulo 256.
        if self.gen3 {
            u16::MAX
        } else {
            255
        }
    }
    fn in_flight(&self, i: usize) -> u16 {
        self.producer[i].wrapping_sub(self.consumer[i]) & self.mask()
    }
    pub(super) fn room(&self) -> bool {
        match self.pending {
            None => true,
            Some(i) => i == 1 && self.in_flight(1) < IN_FLIGHT,
        }
    }

    // One non-aggregated TX response v7, followed by scheduler SSN. The
    // slot is reclaimed whether or not the peer acknowledged the frame:
    // a lost packet is ordinary radio weather, not a firmware failure.
    pub(super) fn complete(&mut self, reply: &[u8]) -> Result<bool> {
        let i = self.pending.ok_or("Intel WLAN unsolicited TX completion")?;
        if reply.len() != 48 || reply[0] != 1 || short(reply, 36) != self.id[i] {
            return Err("Intel WLAN mismatched TX completion");
        }
        // Every frame is answered in order, so exactly one becomes free.
        let next = self.consumer[i].wrapping_add(1) & self.mask();
        if short(reply, 44) & self.mask() != next {
            return Err("Intel WLAN mismatched TX completion");
        }
        fence(Ordering::Acquire);
        self.consumer[i] = next;
        if self.in_flight(i) == 0 {
            self.pending = None;
        }
        // TX_STATUS_SUCCESS or TX_STATUS_DIRECT_DONE
        Ok(matches!(reply[40], 1 | 2))
    }

    // Only the station owner may call this, after matching the BSSID,
    // power/thermal policy, firmware channel and station generation.
    pub(super) fn post(
        &mut self,
        bus: &mut impl Bus,
        mem: &Buffers,
        chain: u32,
        target: &super::client::Target,
        frame: &[u8],
    ) -> Result<()> {
        if !(25..=1548).contains(&frame.len()) || !matches!(chain, 1 | 2) {
            return Err("Intel WLAN invalid TX submission");
        }
        let i = match (frame[0], frame[1]) {
            (0xb0, 0) | (0, 0) => 0, // authentication or association
            (0xc0 | 0xd0, 0x40) => 0, // protected in the host
            (8, 1 | 0x41) => 1,      // associated non-QoS ToDS
            _ => return Err("Intel WLAN unsupported station frame"),
        };
        if self.pending.is_some() && (i == 0 || !self.room()) {
            return Err("Intel WLAN transmit queue full");
        }
        let queue = self.id[i];
        if queue == 0 {
            return Err("Intel WLAN no TX queue");
        }
        let slot = self.producer[i] & (mem.slots(i == 1) - 1);
        // Version 10 swaps flags and offload field and adds eight reserved
        // bytes before the MAC header. Both keep the rate at offset 20.
        let mut command = [0u8; 56];
        // Encryption happens in the host. Management and key exchange use the
        // lowest basic rate, the firmware selects the rate for other data.
        let exchange = i == 1
            && frame[1] & 0x40 == 0
            && target.security != libwifi::WifiSecurity::Open;
        let (flags, rate) = match (i, exchange) {
            (0, _) => (7, (chain << 14) | target.tx_rate),
            (_, true) => (3, (chain << 14) | target.tx_rate),
            _ => (2, 0),
        };
        let mac_words = 12; // MAC header, 16-bit words
        let header = if mem.gen3 { 32 } else { 24 };
        let total = header + 24;
        command[..4].copy_from_slice(&[0x1c, 0, slot as u8, (queue & 31) as u8]);
        command[4..6].copy_from_slice(&(frame.len() as u16).to_le_bytes());
        if mem.gen3 {
            command[6] = flags;
            command[9] = mac_words;
        } else {
            command[7] = mac_words;
            command[8] = flags;
        }
        command[20..24].copy_from_slice(&rate.to_le_bytes());
        command[header..total].copy_from_slice(&frame[..24]);

        let mut tfd = [0; 256];
        tfd[0] = 3;
        let stage = usize::from(self.producer[i] % IN_FLIGHT) * STAGE;
        let base = mem.packet.address + stage as u64;
        for (j, (size, addr)) in [(20, base), (total - 20, base + 64), (frame.len() - 24, base + 128)]
            .into_iter()
            .enumerate()
        {
            let at = 2 + j * 10;
            tfd[at..at + 2].copy_from_slice(&(size as u16).to_le_bytes());
            tfd[at + 2..at + 10].copy_from_slice(&addr.to_le_bytes());
        }
        let count = if mem.gen3 { frame.len() } else { frame.len().div_ceil(4) };
        let bc = (count as u16).to_le_bytes();
        let radio = |bus: &dyn Bus| {
            let gp = bus.read(GP);
            gp != u32::MAX && gp & (CLOCK | RF_ON | SLEEP) == CLOCK | RF_ON
        };
        if !radio(bus) {
            return Err("Intel WLAN radio unavailable before TX");
        }
        owned(bus)?;
        // Pages belong to the same pinned boot context as the command ring.
        // Slot mask and fixed region lengths bound every pointer below.
        unsafe {
            let p = mem.packet.ptr.add(stage);
            core::ptr::copy_nonoverlapping(command.as_ptr(), p, 20);
            core::ptr::copy_nonoverlapping(command.as_ptr().add(20), p.add(64), total - 20);
            core::ptr::copy_nonoverlapping(frame.as_ptr().add(24), p.add(128), frame.len() - 24);
            core::ptr::copy_nonoverlapping(
                bc.as_ptr(),
                mem.bc[i].ptr.add(usize::from(slot) * 2),
                2,
            );
            core::ptr::copy_nonoverlapping(
                tfd.as_ptr(),
                mem.ring[i].ptr.add(usize::from(slot) * 256),
                256,
            );
        }
        fence(Ordering::Release);
        if !radio(bus) {
            return Err("Intel WLAN radio unavailable before TX doorbell");
        }
        owned(bus)?;
        self.producer[i] = self.producer[i].wrapping_add(1) & self.mask();
        self.pending = Some(i);
        bus.write(
            0x460,
            (u32::from(queue) << 16) | u32::from(self.producer[i]),
        );
        Ok(())
    }
}
