//! GSP-RM 570.144, non-confidential physical GPU. Version-0 paired MSGQ
//! rings, page framing and VRPC v3. This is the runtime interface after the
//! GPU owner has started GSP-RM and processed its initialization events.
extern crate alloc;
#[path = "context.rs"]
pub mod context;
#[path = "memory.rs"]
pub mod memory;
use super::{put, read, Error};
use alloc::vec::Vec;

pub const PAGE: usize = 4096;
const MAX_PAGES: usize = 16;
const ELEMENT: usize = 48;
const HEADER: usize = 32;
const PAYLOAD: usize = ELEMENT + HEADER;
const VRPC: u32 = 0x43505256;
const V3: u32 = 0x03000000;
const TIMEOUT_US: u64 = 500_000;
const ALLOC: u32 = 103;
const CONTROL: u32 = 76;
const FREE: u32 = 10;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Command,
    Status,
}

/// Next per-direction queue sequence numbers, including earlier boot traffic.
/// They count messages, not the number of 4 KiB entries in each message.
#[derive(Clone, Copy, Debug, Default)]
pub struct Counters {
    pub tx: u32,
    pub rx: u32,
}

/// Kernel-owned DMA mapping and arbitration. Hold exclusive access from
/// acquire until release or quarantine, including against the interrupt
/// worker. The IRQ can signal wait, but must not consume entries meanwhile.
/// Never map these buffers into user processes.
pub trait Ring {
    fn acquire(&mut self) -> Result<Counters, Error>;
    fn release(&mut self, next: Counters);
    /// Poison and unlock the shared queue on an ambiguous transaction.
    /// Do not reuse mappings or handles until recovery.
    fn quarantine(&mut self);
    fn size(&self, side: Side) -> usize;
    /// Copy from coherent DMA memory, using an atomic load for word reads.
    fn read(&mut self, side: Side, offset: usize, out: &mut [u8]) -> Result<(), Error>;
    /// CPU writes only the command backing store with SWAP_RX. Publish word
    /// writes atomically, after all prior DMA writes are visible.
    fn write(&mut self, offset: usize, data: &[u8]) -> Result<(), Error>;
    fn notify(&mut self) -> Result<(), Error>;
    fn now_us(&self) -> u64;
    /// Bounded sleep or CPU relax. Must return before the given deadline.
    fn wait(&mut self, deadline_us: u64) -> Result<(), Error>;
    /// Dispatch or retain intervening events without recursively using RM.
    fn event(&mut self, function: u32, data: &[u8]) -> Result<(), Error>;
}

/// Populate the CPU-owned command queue before GSP boot. GSP initializes the
/// other half. Runtime attach never resets either side's counters.
pub fn init_command(memory: &mut [u8]) -> Result<(), Error> {
    let n = memory.len();
    if n % PAGE != 0 || n < 3 * PAGE || n > u32::MAX as usize {
        return Err(Error::Invalid);
    }
    memory.fill(0);
    put(memory, 4, n as u32);
    put(memory, 8, PAGE as u32);
    put(memory, 12, (n / PAGE - 1) as u32);
    put(memory, 20, 1); // MSGQ_FLAGS_SWAP_RX
    put(memory, 24, 32);
    put(memory, 28, PAGE as u32);
    Ok(())
}

#[derive(Clone, Copy)]
struct Header {
    count: u32,
    write: u32,
    read: u32,
}

fn header(ring: &mut impl Ring, side: Side) -> Result<Header, Error> {
    let size = ring.size(side);
    if size % PAGE != 0 || size < 3 * PAGE || size > u32::MAX as usize {
        return Err(Error::Invalid);
    }
    let mut h = [0; 36];
    ring.read(side, 0, &mut h)?;
    if read(&h, 0) != 0 || read(&h, 20) != 1 {
        return Err(Error::Unsupported);
    }
    let count = read(&h, 12);
    if read(&h, 4) as usize != size
        || read(&h, 8) != PAGE as u32
        || count as usize != size / PAGE - 1
        || read(&h, 24) != 32
        || read(&h, 28) as usize != PAGE
    {
        return Err(Error::Device);
    }
    Ok(Header {
        count,
        write: read(&h, 16),
        read: read(&h, 32),
    })
}

fn pointer(ring: &mut impl Ring, off: usize, count: u32) -> Result<u32, Error> {
    let mut bytes = [0; 4];
    ring.read(Side::Status, off, &mut bytes)?;
    let v = u32::from_le_bytes(bytes);
    if v >= count {
        return Err(Error::Device);
    }
    Ok(v)
}

fn checksum(bytes: &[u8]) -> u32 {
    bytes
        .chunks_exact(4)
        .fold(0, |sum, w| sum ^ u32::from_le_bytes(w.try_into().unwrap()))
}

fn envelope(buf: &mut [u8], tx: u32, sequence: u32, function: u32, len: usize) {
    buf.fill(0);
    put(buf, 36, tx);
    put(buf, 40, (buf.len() / PAGE) as u32);
    put(buf, 48, V3);
    put(buf, 52, VRPC);
    put(buf, 56, (len - ELEMENT) as u32);
    put(buf, 60, function);
    put(buf, 64, u32::MAX);
    put(buf, 68, u32::MAX);
    put(buf, 72, sequence);
}

/// Two asynchronous, unsequenced VRPCs on a newly initialized command
/// queue. Both have sequence zero inside VRPC. The MSGQ envelope still
/// advances once per command. Use only before exposing memory to the GPU.
pub fn boot_commands(memory: &mut [u8], info: &[u8; 928]) -> Result<Counters, Error> {
    let n = memory.len();
    if n < 4 * PAGE
        || n % PAGE != 0
        || n > u32::MAX as usize
        || read(memory, 0) != 0
        || read(memory, 4) != n as u32
        || read(memory, 8) != PAGE as u32
        || read(memory, 12) != (n / PAGE - 1) as u32
        || read(memory, 16) != 0
        || read(memory, 20) != 1
        || read(memory, 24) != 32
        || read(memory, 28) != PAGE as u32
        || read(memory, 32) != 0
    {
        return Err(Error::Invalid);
    }
    // PACKED_REGISTRY_TABLE with one DWORD entry. Preserve PCI config.
    // Do not request secondary bus reset or suppress GPU ID validation.
    const KEY: &[u8] = b"RMForcePcieConfigSave\0";
    let mut registry = [0; 24 + KEY.len()];
    let size = registry.len() as u32;
    put(&mut registry, 0, size);
    put(&mut registry, 4, 1);
    put(&mut registry, 8, 24);
    registry[12] = 1;
    put(&mut registry, 16, 1);
    put(&mut registry, 20, 4);
    registry[24..].copy_from_slice(KEY);
    for (i, (function, data)) in [(72, info.as_slice()), (73, registry.as_slice())]
        .into_iter()
        .enumerate()
    {
        let frame = &mut memory[(i + 1) * PAGE..(i + 2) * PAGE];
        envelope(frame, i as u32, 0, function, PAYLOAD + data.len());
        frame[PAYLOAD..PAYLOAD + data.len()].copy_from_slice(data);
        let sum = checksum(frame);
        put(frame, 32, sum);
    }
    put(memory, 16, 2);
    Ok(Counters { tx: 2, rx: 0 })
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Status {
    pub result: u32,
    pub private: u32,
    pub rm: u32,
}

/// A single physical RM client. The same Ring arbiter must also coordinate
/// all other GSP clients on the adapter. Requests use the flat 570.144 ABI.
pub struct Transport<T: Ring> {
    ring: T,
    client: u32,
    buffer: Vec<u8>,
    poisoned: bool,
    last: Option<Status>,
}

impl<T: Ring> Transport<T> {
    pub fn new(ring: T, client: u32) -> Result<Self, Error> {
        if client == 0 {
            return Err(Error::Invalid);
        }
        // Never put a firmware-sized 64 KiB message on the kernel stack.
        let mut buffer = Vec::new();
        buffer
            .try_reserve_exact(PAGE * MAX_PAGES)
            .map_err(|_| Error::Device)?;
        buffer.resize(PAGE * MAX_PAGES, 0);
        Ok(Self {
            ring,
            client,
            buffer,
            poisoned: false,
            last: None,
        })
    }

    pub fn last_status(&self) -> Option<Status> {
        self.last
    }

    pub fn control(&mut self, object: u32, cmd: u32, data: &mut [u8]) -> Result<(), Error> {
        if object == 0 || cmd == 0 {
            return Err(Error::Invalid);
        }
        self.call(CONTROL, &[self.client, object, cmd], 24, data)
    }
    pub fn alloc(
        &mut self,
        parent: u32,
        handle: u32,
        class: u32,
        params: &mut [u8],
    ) -> Result<(), Error> {
        if parent == 0 || handle == 0 || handle == parent || class == 0 {
            return Err(Error::Invalid);
        }
        self.call(ALLOC, &[self.client, parent, handle, class], 32, params)
    }
    pub fn free(&mut self, handle: u32) -> Result<(), Error> {
        if handle == 0 || handle == self.client {
            return Err(Error::Invalid);
        }
        self.call(FREE, &[self.client, 0, handle], 16, &mut [])
    }

    fn call(
        &mut self,
        function: u32,
        ids: &[u32],
        fixed: usize,
        data: &mut [u8],
    ) -> Result<(), Error> {
        self.last = None;
        if self.poisoned {
            return Err(Error::Closed);
        }
        if data.len() > self.buffer.len() - PAYLOAD - fixed {
            return Err(Error::Invalid);
        }
        let mut seq = self.ring.acquire()?;
        let result = self.exchange(function, ids, fixed, data, &mut seq);
        match result {
            Ok(status) => {
                self.last = Some(status);
                self.ring.release(seq);
                if status.result == 0xff100009 {
                    Err(Error::Unsupported)
                } else if status.result != 0 || status.rm != 0 {
                    Err(Error::Device)
                } else {
                    Ok(())
                }
            }
            Err(e) => {
                // A late response cannot safely be mistaken for a new one.
                // Keep both DMA buffers pinned even if RM allocation failed.
                self.poisoned = true;
                self.ring.quarantine();
                Err(e)
            }
        }
    }

    /// Consume GSP_INIT_DONE before the first RM client allocation. Firmware
    /// initializes its queue earlier, so a valid header alone is insufficient.
    /// The two asynchronous boot commands already used tx sequence 0 and 1.
    pub fn wait_for_init(&mut self) -> Result<(), Error> {
        if self.poisoned {
            return Err(Error::Closed);
        }
        let mut seq = self.ring.acquire()?;
        let result = (|| {
            let cmd = header(&mut self.ring, Side::Command)?;
            let status = header(&mut self.ring, Side::Status)?;
            if seq.tx != 2
                || seq.rx != 0
                || cmd.write != 2
                || cmd.read != 0
                || status.write >= status.count
                || status.read >= cmd.count
            {
                return Err(Error::Device);
            }
            let deadline = self.ring.now_us().saturating_add(5_000_000);
            let mut tail = cmd.read;
            loop {
                let end = self.receive(status.count, &mut tail, &mut seq, deadline)?;
                let op = read(&self.buffer, 60);
                if op <= 0x1000 {
                    return Err(Error::Device);
                }
                if op != 0x1001 {
                    self.ring.event(op, &self.buffer[PAYLOAD..end])?;
                }
                self.ring.write(32, &tail.to_le_bytes())?;
                if op == 0x1001 {
                    return Ok(());
                }
            }
        })();
        if result.is_ok() {
            self.ring.release(seq);
        } else {
            self.poisoned = true;
            self.ring.quarantine();
        }
        result
    }

    fn receive(
        &mut self,
        count: u32,
        tail: &mut u32,
        seq: &mut Counters,
        deadline: u64,
    ) -> Result<usize, Error> {
        loop {
            if self.ring.now_us() >= deadline {
                return Err(Error::Timeout);
            }
            let head = pointer(&mut self.ring, 16, count)?;
            let avail = (head + count - *tail) % count;
            if avail == 0 {
                self.ring.wait(deadline)?;
                continue;
            }
            let b = &mut self.buffer;
            self.ring
                .read(Side::Status, (*tail as usize + 1) * PAGE, &mut b[..PAGE])?;
            let n = read(b, 40);
            let rpc_len = read(b, 56) as usize;
            if n == 0
                || n > MAX_PAGES as u32
                || n > avail
                || rpc_len < HEADER
                || rpc_len > b.len() - ELEMENT
                || (rpc_len + ELEMENT).div_ceil(PAGE) != n as usize
                || read(b, 48) != V3
                || read(b, 52) != VRPC
                || read(b, 36) != seq.rx
            {
                return Err(Error::Device);
            }
            for i in 1..n {
                let slot = (*tail + i) % count;
                let start = i as usize * PAGE;
                self.ring.read(
                    Side::Status,
                    (slot as usize + 1) * PAGE,
                    &mut b[start..start + PAGE],
                )?;
            }
            let end = ELEMENT + rpc_len;
            if checksum(&b[..((end + 7) & !7)]) != 0 {
                return Err(Error::Device);
            }
            *tail = (*tail + n) % count;
            seq.rx = seq.rx.wrapping_add(1);
            return Ok(end);
        }
    }

    fn exchange(
        &mut self,
        function: u32,
        ids: &[u32],
        fixed: usize,
        data: &mut [u8],
        seq: &mut Counters,
    ) -> Result<Status, Error> {
        let cmd = header(&mut self.ring, Side::Command)?;
        let status = header(&mut self.ring, Side::Status)?;
        // With SWAP_RX the peer's read pointer is stored next to its write
        // pointer. Each of these indexes the *other* backing store.
        if cmd.write >= cmd.count
            || status.write >= status.count
            || cmd.read >= status.count
            || status.read >= cmd.count
        {
            return Err(Error::Device);
        }
        let deadline = self.ring.now_us().saturating_add(TIMEOUT_US);
        let len = PAYLOAD + fixed + data.len();
        let pages = len.div_ceil(PAGE) as u32;
        if pages >= cmd.count {
            return Err(Error::Invalid);
        }
        let tx = seq.tx;
        let buf = &mut self.buffer[..pages as usize * PAGE];
        envelope(buf, tx, tx, function, len);
        for (i, &id) in ids.iter().enumerate() {
            put(buf, PAYLOAD + 4 * i, id);
        }
        // Legacy R570 memory operations have neither the object wrapper's
        // parameter length nor a common status field.
        let wrapped = matches!(function, ALLOC | CONTROL);
        let code = PAYLOAD + ids.len() * 4;
        if wrapped {
            put(buf, code + 4, data.len() as u32);
        }
        buf[PAYLOAD + fixed..len].copy_from_slice(data);
        let sum = checksum(buf);
        put(buf, 32, sum);

        loop {
            let tail = pointer(&mut self.ring, 32, cmd.count)?;
            let free = (tail + cmd.count - cmd.write - 1) % cmd.count;
            if free >= pages {
                break;
            }
            if self.ring.now_us() >= deadline {
                return Err(Error::Timeout);
            }
            self.ring.wait(deadline)?;
        }
        for (i, chunk) in buf.chunks_exact(PAGE).enumerate() {
            let slot = (cmd.write + i as u32) % cmd.count;
            self.ring.write((slot as usize + 1) * PAGE, chunk)?;
        }
        self.ring
            .write(16, &((cmd.write + pages) % cmd.count).to_le_bytes())?;
        seq.tx = seq.tx.wrapping_add(1);
        self.ring.notify()?;

        let mut tail = cmd.read;
        loop {
            let end = self.receive(status.count, &mut tail, seq, deadline)?;
            let b = &self.buffer;
            let op = read(b, 60);
            if op >= 0x1000 {
                self.ring.event(op, &b[PAYLOAD..end])?;
                self.ring.write(32, &tail.to_le_bytes())?;
                continue;
            }
            // Only a matching function, RPC sequence, client, handles and
            // operation may complete this request. Never copy a failed reply.
            if op != function
                || read(b, 72) != tx
                || end < PAYLOAD + fixed
                || ids
                    .iter()
                    .enumerate()
                    .any(|(i, id)| read(b, PAYLOAD + i * 4) != *id)
            {
                return Err(Error::Device);
            }
            let result = Status {
                result: read(b, 64),
                private: read(b, 68),
                rm: match function {
                    memory::IMPORT => 0,
                    memory::MAP if end == PAYLOAD + 56 => read(b, PAYLOAD + 48),
                    memory::UNMAP if end == PAYLOAD + 40 => read(b, PAYLOAD + 32),
                    memory::MAP | memory::UNMAP => return Err(Error::Device),
                    _ => read(b, code),
                },
            };
            if result.result == u32::MAX || result.rm == u32::MAX {
                // PENDING cannot establish that an allocation failed or
                // that a handle is safe to free.
                return Err(Error::Device);
            }
            let success = result.result == 0 && result.rm == 0;
            if success && (end != len || (wrapped && read(b, code + 4) as usize != data.len())) {
                return Err(Error::Device);
            }
            self.ring.write(32, &tail.to_le_bytes())?;
            if success {
                data.copy_from_slice(&b[PAYLOAD + fixed..end]);
            }
            return Ok(result);
        }
    }
}
