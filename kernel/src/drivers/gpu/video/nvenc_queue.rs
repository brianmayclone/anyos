//! CPU side of a private AD102 NVENC channel. All mappings and the work
//! submission register come from the PCI owner, never from a user process.
use super::nvenc::{self, Binding, Error, Queue, Submit, ENTRIES, FENCE};
use core::{
    ptr::NonNull,
    slice,
    sync::atomic::{fence, Ordering},
};

// C56F USERD. CA6F has no public GPGet at this offset.
const GET: usize = 0x88 / 4;
const PUT: usize = 0x8c / 4;

pub struct Mapping {
    pub binding: Binding,
    pub workspace: NonNull<u8>,
    pub bytes: usize,
    pub userd: NonNull<u32>,
    /// Address of WORK_SUBMIT in the channel's mapped USERMODE aperture.
    pub doorbell: NonNull<u32>,
    /// NvNotification.status for the channel error notifier.
    pub error_status: NonNull<u16>,
}

/// # Safety
/// The owner pins an exclusive workspace, a zeroed USERD page, the
/// RM-provided doorbell and an initially clear error notifier. The CPU
/// addresses must stay valid and disjoint, with coherent DMA and uncached
/// MMIO, through teardown. Quarantine stops DMA or retains all pages and
/// RM objects until reset. The transport must serialize RPCs for the GSP.
pub unsafe trait Owner: Send + 'static {
    type Gsp: super::gsp_queue::Owner + 'static;
    fn rm(&mut self) -> &mut nvenc::rpc::Transport<super::gsp_queue::Endpoint<Self::Gsp>>;
    fn pin(&mut self) -> Result<Mapping, Error>;
    fn quarantine(&mut self);
}

pub struct Mapped<O: Owner> {
    owner: O,
    memory: Mapping,
    last: u32,
    lost: bool,
}

// The owner holds the kernel mappings across CPU migration. Only one
// submitter has access to a channel at a time.
unsafe impl<O: Owner> Send for Mapped<O> {}

impl<O: Owner> Mapped<O> {
    pub fn new(mut owner: O, device: u16) -> Result<Self, Error> {
        if device != 0x2684 {
            return Err(Error::Unsupported);
        }
        let memory = owner.pin()?;
        if memory.binding.vendor != 0x10de
            || memory.binding.device != device
            || memory.bytes < FENCE + 4
            || memory.bytes > isize::MAX as usize
            || !memory.workspace.as_ptr().cast::<u32>().is_aligned()
            || !memory.userd.as_ptr().is_aligned()
            || !memory.doorbell.as_ptr().is_aligned()
            || !memory.error_status.as_ptr().is_aligned()
        {
            owner.quarantine();
            return Err(Error::Invalid);
        }
        Ok(Self {
            owner,
            memory,
            last: 0,
            lost: false,
        })
    }
}

/// # Safety
/// The pinned mappings must obey Owner's contract. The queue is idle on
/// entry. On error the caller must quarantine the channel before reuse.
pub(super) unsafe fn publish(
    m: &Mapping,
    last: u32,
    job: Submit,
    mut now_us: impl FnMut() -> u64,
    mut yield_once: impl FnMut(),
) -> Result<(), Error> {
    if last.checked_add(1) != Some(job.sequence)
        || job.put != job.sequence % ENTRIES
        || job.fence_offset != FENCE
        || !(1..=100_000).contains(&job.timeout_us)
    {
        return Err(Error::Invalid);
    }
    let get = m.userd.as_ptr().add(GET);
    let put = m.userd.as_ptr().add(PUT);
    let status = m.error_status.as_ptr();
    let done = m.workspace.as_ptr().add(FENCE).cast::<u32>();
    if get.read_volatile() != last % ENTRIES
        || put.read_volatile() != last % ENTRIES
        || status.read_volatile() != 0
        || done.read_volatile() != 0
    {
        return Err(Error::Device);
    }
    let start = now_us();
    // Complete all CPU accesses before the GPU can observe the FIFO entry.
    core::arch::asm!("mfence", options(nostack, preserves_flags));
    put.write_volatile(job.put);
    core::arch::asm!("sfence", options(nostack, preserves_flags));
    m.doorbell.as_ptr().write_volatile(job.token);
    loop {
        let seen = done.read_volatile();
        let cursor = get.read_volatile();
        if status.read_volatile() != 0
            || (seen != 0 && seen != job.sequence)
            || (cursor != last % ENTRIES && cursor != job.put)
        {
            return Err(Error::Device);
        }
        if seen == job.sequence && cursor == job.put {
            fence(Ordering::Acquire);
            return Ok(());
        }
        if now_us().wrapping_sub(start) >= job.timeout_us as u64 {
            return Err(Error::Timeout);
        }
        yield_once();
    }
}

impl<O: Owner> Queue for Mapped<O> {
    fn binding(&self) -> Binding {
        self.memory.binding
    }

    fn workspace(&mut self) -> &mut [u8] {
        if self.lost {
            return &mut [];
        }
        unsafe { slice::from_raw_parts_mut(self.memory.workspace.as_ptr(), self.memory.bytes) }
    }

    fn control(&mut self, object: u32, cmd: u32, data: &mut [u8]) -> Result<(), Error> {
        if self.lost {
            return Err(Error::Closed);
        }
        self.owner.rm().control(object, cmd, data)
    }

    fn alloc(
        &mut self,
        parent: u32,
        handle: u32,
        class: u32,
        params: &mut [u8],
    ) -> Result<(), Error> {
        if self.lost {
            return Err(Error::Closed);
        }
        self.owner.rm().alloc(parent, handle, class, params)
    }

    fn free(&mut self, handle: u32) -> Result<(), Error> {
        if self.lost {
            return Err(Error::Closed);
        }
        self.owner.rm().free(handle)
    }

    fn publish_and_wait(&mut self, job: Submit) -> Result<(), Error> {
        if self.lost {
            return Err(Error::Closed);
        }
        let result = unsafe {
            publish(
                &self.memory,
                self.last,
                job,
                || crate::arch::x86::pit::real_ms_since_boot().wrapping_mul(1000),
                crate::task::scheduler::schedule,
            )
        };
        if result.is_err() {
            self.quarantine();
        } else {
            self.last = job.sequence;
        }
        result
    }

    fn quarantine(&mut self) {
        if !self.lost {
            self.lost = true;
            self.owner.quarantine();
        }
    }
}
