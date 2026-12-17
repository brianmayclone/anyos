//! CPU access to a pair of MSGQ v0 buffers already handed to GSP.
//! A single device may have many clients, but they share one sequence
//! space and exactly one consumer of status entries.
use super::nvenc::{
    rpc::{Counters, Ring, Side, PAGE},
    Error,
};
use alloc::sync::Arc;
use core::{
    ptr::NonNull,
    sync::atomic::{fence, AtomicU32, AtomicU8, Ordering},
};

#[derive(Clone, Copy)]
pub struct Area {
    pub base: NonNull<u32>,
    pub bytes: usize,
}

/// # Safety
/// Both regions are dedicated, coherent, pinned DMA, allocated for the
/// GSP lifetime. No other CPU user or interrupt handler touches the pair.
/// The owner must retain them on failure until GSP has stopped. notify
/// signals the GSP command interrupt on the bound PCI device. event must
/// handle or enqueue the event without waiting on this same transport.
pub unsafe trait Owner: Send + Sync {
    fn buffers(&self) -> (Area, Area);
    fn notify(&self) -> Result<(), Error>;
    fn event(&self, function: u32, payload: &[u8]) -> Result<(), Error>;
    fn quarantine(&self);
}

const IDLE: u8 = 0;
const ACQUIRED: u8 = 1;
const LOST: u8 = 2;

pub struct Device<O: Owner> {
    owner: O,
    command: Area,
    status: Area,
    state: AtomicU8,
    tx: AtomicU32,
    rx: AtomicU32,
}

// Pins outlive all CPU views. The state transition serializes DMA access.
unsafe impl<O: Owner> Sync for Device<O> {}
unsafe impl<O: Owner> Send for Device<O> {}

impl<O: Owner> Device<O> {
    pub fn attach(owner: O, next: Counters) -> Result<Arc<Self>, Error> {
        let (command, status) = owner.buffers();
        let bounds = |a: Area| {
            let start = a.base.as_ptr() as usize;
            if start % 4 != 0
                || a.bytes % PAGE != 0
                || a.bytes < PAGE * 3
                || a.bytes > u32::MAX as usize
            {
                return Err(Error::Invalid);
            }
            Ok((start, start.checked_add(a.bytes).ok_or(Error::Invalid)?))
        };
        let (a, b) = bounds(command)?;
        let (c, d) = bounds(status)?;
        if a < d && c < b {
            return Err(Error::Invalid);
        }
        Ok(Arc::new(Self {
            owner,
            command,
            status,
            state: AtomicU8::new(IDLE),
            tx: AtomicU32::new(next.tx),
            rx: AtomicU32::new(next.rx),
        }))
    }

    pub fn endpoint(self: &Arc<Self>) -> Endpoint<O> {
        Endpoint {
            device: self.clone(),
            acquired: false,
        }
    }
}

pub struct Endpoint<O: Owner> {
    device: Arc<Device<O>>,
    acquired: bool,
}

impl<O: Owner> Endpoint<O> {
    fn area(&self, side: Side) -> Area {
        match side {
            Side::Command => self.device.command,
            Side::Status => self.device.status,
        }
    }

    fn access(&self, side: Side, offset: usize, n: usize) -> Result<*mut u32, Error> {
        let region = self.area(side);
        if !self.acquired
            || n == 0
            || (offset | n) % 4 != 0
            || offset.checked_add(n).is_none_or(|end| end > region.bytes)
        {
            return Err(Error::Invalid);
        }
        Ok(unsafe { region.base.as_ptr().add(offset / 4) })
    }
}

impl<O: Owner> Ring for Endpoint<O> {
    fn acquire(&mut self) -> Result<Counters, Error> {
        if self.acquired {
            return Err(Error::Invalid);
        }
        let start = self.now_us();
        loop {
            match self.device.state.compare_exchange(
                IDLE,
                ACQUIRED,
                Ordering::Acquire,
                Ordering::Relaxed,
            ) {
                Ok(_) => break,
                Err(LOST) => return Err(Error::Closed),
                Err(_) => self.wait(start.saturating_add(500_000))?,
            }
        }
        self.acquired = true;
        Ok(Counters {
            tx: self.device.tx.load(Ordering::Relaxed),
            rx: self.device.rx.load(Ordering::Relaxed),
        })
    }

    fn release(&mut self, next: Counters) {
        if !self.acquired {
            return;
        }
        self.device.tx.store(next.tx, Ordering::Relaxed);
        self.device.rx.store(next.rx, Ordering::Relaxed);
        self.acquired = false;
        self.device.state.store(IDLE, Ordering::Release);
    }

    fn quarantine(&mut self) {
        if self.acquired {
            self.acquired = false;
            self.device.state.store(LOST, Ordering::Release);
            self.device.owner.quarantine();
        }
    }

    fn size(&self, side: Side) -> usize {
        self.area(side).bytes
    }

    fn read(&mut self, side: Side, offset: usize, out: &mut [u8]) -> Result<(), Error> {
        let src = self.access(side, offset, out.len())?;
        for (i, dst) in out.chunks_exact_mut(4).enumerate() {
            dst.copy_from_slice(&unsafe { src.add(i).read_volatile() }.to_le_bytes());
        }
        fence(Ordering::Acquire);
        Ok(())
    }

    fn write(&mut self, offset: usize, data: &[u8]) -> Result<(), Error> {
        // Only the two CPU-owned cursors and complete message pages.
        if !(matches!(offset, 16 | 32) && data.len() == 4)
            && !(offset >= PAGE && offset % PAGE == 0 && data.len() == PAGE)
        {
            return Err(Error::Invalid);
        }
        let dst = self.access(Side::Command, offset, data.len())?;
        if offset < PAGE {
            unsafe {
                core::arch::asm!("mfence", options(nostack, preserves_flags));
            }
        }
        for (i, w) in data.chunks_exact(4).enumerate() {
            unsafe {
                dst.add(i)
                    .write_volatile(u32::from_le_bytes(w.try_into().unwrap()));
            }
        }
        Ok(())
    }

    fn notify(&mut self) -> Result<(), Error> {
        if !self.acquired {
            return Err(Error::Invalid);
        }
        unsafe {
            core::arch::asm!("sfence", options(nostack, preserves_flags));
        }
        self.device.owner.notify()
    }

    fn now_us(&self) -> u64 {
        crate::arch::x86::pit::real_ms_since_boot().wrapping_mul(1000)
    }

    fn wait(&mut self, deadline: u64) -> Result<(), Error> {
        if self.now_us() >= deadline {
            return Err(Error::Timeout);
        }
        crate::task::scheduler::schedule();
        Ok(())
    }

    fn event(&mut self, function: u32, data: &[u8]) -> Result<(), Error> {
        if !self.acquired {
            return Err(Error::Invalid);
        }
        self.device.owner.event(function, data)
    }
}

impl<O: Owner> Drop for Endpoint<O> {
    fn drop(&mut self) {
        self.quarantine();
    }
}
