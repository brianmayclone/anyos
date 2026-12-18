//! Published boot allocations have one owner through the entire DMA lifetime.
//! A firmware status timeout is never proof that the hardware is stopped.
use super::super::fsp;
use super::{
    address::{reserve, Plan, Run, Span},
    *,
};
use core::sync::atomic::{fence, Ordering};

#[derive(Debug, PartialEq, Eq)]
pub enum Failure {
    Layout,
    Ownership,
    Mapping,
    Fsp(fsp::Error),
    Queue,
}

/// # Safety
/// A domain exclusively owns the specified GB202 PCI function and RM port.
/// claim must check the live GOP owner, BARs, memory size and reservations,
/// secure exclusive device access and reserve both spans. map must install
/// coherent, pinned, function-private DMA mappings with the stated rights.
/// commit must synchronize the IOMMU before allowing device access. retire
/// must handle partial acquisition, stop any outstanding DMA and remove all
/// mappings before returning true. On false all resources stay quarantined.
pub unsafe trait Domain: fsp::Registers {
    fn claim(&mut self, device: &BootDevice, vram: Span, aperture: Span) -> bool;
    fn map(&mut self, run: Run) -> bool;
    fn commit(&mut self) -> bool;
    fn retire(&mut self) -> bool;
}

struct Lease<P: Memory, D: Domain> {
    plan: Plan<P>,
    domain: D,
}

pub struct Session<P: Memory, D: Domain> {
    lease: Option<Lease<P, D>>,
    pub counters: rpc::Counters,
    pub command: *mut u32,
    pub status: *mut u32,
    pub queue_bytes: usize,
}

impl<P: Memory, D: Domain> Session<P, D> {
    pub fn domain(&self) -> &D {
        &self.lease.as_ref().unwrap().domain
    }
}

impl<P: Memory, D: Domain> Drop for Session<P, D> {
    fn drop(&mut self) {
        if let Some(mut lease) = self.lease.take() {
            if !lease.domain.retire() {
                // Both the device's mappings and its physical pages must
                // outlive an undrained GPU. Never recycle just one of them.
                core::mem::forget(lease);
            }
        }
    }
}

/// # Safety
/// The page run owns stable, exclusive physical backing. Moving its
/// descriptor leaves its CPU mapping and device-visible pages unchanged.
pub unsafe trait PinnedMemory: Memory {}

impl<P: PinnedMemory> Stage<P> {
    pub fn start<D: Domain>(
        mut self,
        mut domain: D,
        device: BootDevice,
        aperture: Span,
        scanout: Span,
        other: &[Span],
    ) -> Result<Session<P, D>, Failure> {
        let counters = self.queue_boot(device).map_err(|_| Failure::Layout)?;
        let fb = fsp::fb_mib(&mut domain).map_err(Failure::Fsp)?;
        if self.wpr.bytes()[128..136] != heap_size(fb).map_err(|_| Failure::Layout)?.to_le_bytes() {
            return Err(Failure::Layout);
        }
        let vram =
            reserve(fb, self.minimum_fb_bytes, scanout, other).map_err(|_| Failure::Layout)?;
        let mut plan = self.relocate(aperture).map_err(|_| Failure::Layout)?;
        let shared = plan.stage.shared.bytes_mut();
        let size = QUEUE_PAGES * PAGE;
        let command = shared[PAGE..].as_mut_ptr().cast::<u32>();
        let status = shared[PAGE + size..].as_mut_ptr().cast::<u32>();
        if !command.is_aligned() || !status.is_aligned() {
            return Err(Failure::Layout);
        }
        let mut session = Session {
            lease: Some(Lease { plan, domain }),
            counters,
            command,
            status,
            queue_bytes: size,
        };
        let lease = session.lease.as_mut().unwrap();
        let io = &mut lease.domain;
        let p = &lease.plan;
        if !io.claim(&device, vram, p.extent) {
            return Err(Failure::Ownership);
        }
        for &run in &p.runs {
            if !io.map(run) {
                return Err(Failure::Mapping);
            }
        }
        fence(Ordering::SeqCst);
        if !io.commit() {
            return Err(Failure::Mapping);
        }
        // SAFETY: all address ranges in the exclusively owned staging
        // image were translated, mapped and committed. Session protects
        // the pins even on a failed or uncertain hardware handoff.
        unsafe { fsp::start_fmc(io, &p.stage.cot, p.stage.app_version) }.map_err(Failure::Fsp)?;
        for _ in 0..5000 {
            // SAFETY: the status page stays pinned and CPU accessible.
            // Only firmware initializes this header. Wait for SWAP_RX.
            let field = |i: usize| unsafe { status.add(i).read_volatile() };
            if field(5) == 1 {
                fence(Ordering::Acquire);
                if field(0) == 0
                    && field(1) == size as u32
                    && field(2) == PAGE as u32
                    && field(3) == (QUEUE_PAGES - 1) as u32
                    && field(4) < field(3)
                    && field(6) == 32
                    && field(7) == PAGE as u32
                    && field(8) < field(3)
                {
                    return Ok(session);
                }
            }
            io.wait_ms();
        }
        Err(Failure::Queue)
    }
}
