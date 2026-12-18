//! Allocate a C96F channel and CEC0 compute object under a private graphics
//! TSG on a live GB202 R570.144 GSP-RM. This stage deliberately consumes
//! pinned mappings, not guessed BAR offsets or physical addresses.
use super::{
    compute::{glass, valid_range, Binding, ChannelLease, WeightLease, GP_PUT},
    native::Adapter,
    rpc,
};
use alloc::boxed::Box;
use core::{
    ptr::{read_volatile, write_bytes},
    sync::atomic::{fence, AtomicBool, Ordering},
};

const CLASSLIST: u32 = 0x00800292;
const TOKEN: u32 = 0xc36f0108;
const SCHEDULE_GROUP: u32 = 0xa06c0101;
const C96F: u32 = 0xc96f;
const CEC0: u32 = 0xcec0;

pub(crate) trait Client {
    fn accepts(&self, _ids: Objects) -> bool {
        true
    }
    fn abandon(&self) {}
    fn control(&mut self, object: u32, op: u32, data: &mut [u8]) -> bool;
    fn alloc(&mut self, parent: u32, object: u32, class: u32, data: &mut [u8]) -> bool;
    fn free(&mut self, object: u32) -> bool;
}

impl<T: rpc::Ring> Client for rpc::Transport<T> {
    fn control(&mut self, object: u32, op: u32, data: &mut [u8]) -> bool {
        self.control(object, op, data).is_ok()
    }
    fn alloc(&mut self, parent: u32, object: u32, class: u32, data: &mut [u8]) -> bool {
        self.alloc(parent, object, class, data).is_ok()
    }
    fn free(&mut self, object: u32) -> bool {
        self.free(object).is_ok()
    }
}

impl<T: rpc::Ring> Client for rpc::context::Graphics<T> {
    fn accepts(&self, ids: Objects) -> bool {
        let h = self.handles();
        (h.device, h.group, h.share, h.vaspace) == (ids.device, ids.group, ids.context, ids.vaspace)
            && [ids.userd, ids.notifier, ids.channel, ids.compute]
                .into_iter()
                .all(|id| self.unused(id))
    }
    fn abandon(&self) {
        self.quarantine();
    }
    fn control(&mut self, object: u32, op: u32, data: &mut [u8]) -> bool {
        self.client()
            .is_some_and(|rm| rm.control(object, op, data).is_ok())
    }
    fn alloc(&mut self, parent: u32, object: u32, class: u32, data: &mut [u8]) -> bool {
        self.client()
            .is_some_and(|rm| rm.alloc(parent, object, class, data).is_ok())
    }
    fn free(&mut self, object: u32) -> bool {
        self.client().is_some_and(|rm| rm.free(object).is_ok())
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Objects {
    pub device: u32,
    pub group: u32,
    pub context: u32,
    pub vaspace: u32,
    pub userd: u32,
    pub notifier: u32,
    pub channel: u32,
    pub compute: u32,
    pub ring_va: u64,
    pub usermode_class: u32,
}

/// # Safety
/// Same ownership, notifier, pin, fault, reset and quarantine requirements
/// as ChannelLease. The RM client owns a fresh empty graphics TSG, context
/// share, private GPU VA space, zeroed USERD and notifier on this PCI function.
/// The two new handles must be unused. ring_va maps exactly Binding.ring in
/// this VA space. No other producer can schedule this group. On ambiguous
/// RPC outcomes the owner must retain the pins even during Drop.
pub(crate) unsafe trait Owner: Send + Sync + 'static {
    type Rm: Client;
    fn rm(&mut self) -> &mut Self::Rm;
    fn mappings(&self) -> (Binding, Objects);
    fn micros(&self) -> u64;
    fn faulted(&self) -> bool;
    fn quarantine(&self);
}

struct Channel<O: Owner> {
    owner: O,
    b: Binding,
    ids: Objects,
    stage: u8,
    lost: AtomicBool,
}

fn put(out: &mut [u8], offset: usize, n: u32) {
    out[offset..offset + 4].copy_from_slice(&n.to_le_bytes());
}

/// All allocations are made through the R570 client. No channel is enabled
/// until both objects and the work-submit token have been confirmed.
pub(crate) fn open_glass<O: Owner>(
    adapter: Adapter,
    mut owner: O,
) -> Option<Box<dyn ChannelLease>> {
    let (b, ids) = owner.mappings();
    let handles = [
        ids.device,
        ids.group,
        ids.context,
        ids.vaspace,
        ids.userd,
        ids.notifier,
        ids.channel,
        ids.compute,
    ];
    let ring = ids.ring_va;
    let size = glass::GLASS_WORKSPACE_SIZE;
    if b.adapter != adapter
        || adapter.pci_id != 0x2b8510de
        || !b.valid_size(size)
        || handles
            .iter()
            .enumerate()
            .any(|(i, h)| *h == 0 || handles[..i].contains(h))
        || !matches!(ids.usermode_class, 0xc661 | 0xc761)
        || owner.faulted()
        || !owner.rm().accepts(ids)
        || ring & 4095 != 0
    {
        return None;
    }
    let bytes = b.entries as usize * 8;
    if !valid_range(ring, bytes, 40)
        || !b.local.disjoint(ring, bytes)
        || (ring < b.work.va + size as u64 && b.work.va < ring + bytes as u64)
    {
        return None;
    }
    let mut list = [0; 404];
    if !owner.rm().control(ids.device, CLASSLIST, &mut list) {
        return None;
    }
    let count = u32::from_le_bytes(list[..4].try_into().ok()?) as usize;
    if count > 100
        || ![ids.usermode_class, C96F, CEC0].iter().all(|c| {
            list[4..]
                .chunks_exact(4)
                .take(count)
                .any(|p| p == c.to_le_bytes())
        })
    {
        return None;
    }
    // SAFETY: private coherent pins at zero producer index. No RM channel
    // exists yet. The driver never rewinds an active ring.
    unsafe {
        if read_volatile((b.userd + GP_PUT) as *const u32) != 0 {
            return None;
        }
        write_bytes(b.ring as *mut u8, 0, bytes);
    }
    fence(Ordering::SeqCst);
    // NV_CHANNEL_ALLOC_PARAMS, 64-bit. Graphics engine 0, USERD offset 0,
    // delayed scheduling, deny physical CE and privileged authentication.
    let mut params = [0; 368];
    put(&mut params, 0, ids.notifier);
    params[8..16].copy_from_slice(&ring.to_le_bytes());
    put(&mut params, 16, b.entries);
    put(&mut params, 20, (1 << 6) | (1 << 7) | (1 << 22));
    put(&mut params, 24, ids.context);
    put(&mut params, 28, ids.vaspace);
    put(&mut params, 32, ids.userd);
    put(&mut params, 136, 1);
    if !owner.rm().alloc(ids.group, ids.channel, C96F, &mut params) {
        return None;
    }
    let mut ch = Channel {
        owner,
        b,
        ids,
        stage: 1,
        lost: AtomicBool::new(false),
    };
    if !ch.owner.rm().alloc(ids.channel, ids.compute, CEC0, &mut []) {
        return None;
    }
    ch.stage = 2;
    let mut token = [0xff; 4];
    if !ch.owner.rm().control(ids.channel, TOKEN, &mut token) || token == [0xff; 4] {
        return None;
    }
    ch.b.token = u32::from_le_bytes(token);
    ch.stage = 3;
    if !ch
        .owner
        .rm()
        .control(ids.group, SCHEDULE_GROUP, &mut [1, 0])
        || ch.owner.faulted()
    {
        return None;
    }
    Some(Box::new(ch))
}

// SAFETY: the owner supplies all pins. This wrapper adds only one private
// channel and releases it in reverse order before dropping the owner.
unsafe impl<O: Owner> ChannelLease for Channel<O> {
    fn binding(&self) -> Binding {
        self.b
    }
    fn allocate_weights(&self, _: usize) -> Option<Box<dyn WeightLease>> {
        None
    }
    fn micros(&self) -> u64 {
        self.owner.micros()
    }
    fn faulted(&self) -> bool {
        self.lost.load(Ordering::Acquire) || self.owner.faulted()
    }
    fn quarantine(&self) {
        if !self.lost.swap(true, Ordering::AcqRel) {
            self.owner.quarantine();
        }
    }
}

impl<O: Owner> Drop for Channel<O> {
    fn drop(&mut self) {
        if self.lost.load(Ordering::Acquire) || self.owner.faulted() {
            self.owner.rm().abandon();
            self.quarantine();
            return;
        }
        let rm = self.owner.rm();
        if (self.stage == 3 && !rm.control(self.ids.group, SCHEDULE_GROUP, &mut [0, 0]))
            || (self.stage >= 2 && !rm.free(self.ids.compute))
            || !rm.free(self.ids.channel)
        {
            rm.abandon();
            self.quarantine();
        }
    }
}
