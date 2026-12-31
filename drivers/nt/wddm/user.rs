// SPDX-License-Identifier: MIT
//! The calls of Windows graphics drivers in programs, D3DKMT, see #3105.
//!
//! The Vulkan driver of a card maker runs inside the program and reaches its
//! kernel driver through these functions of gdi32. This file takes a call apart
//! and checks it. It knows no card: `Adapters` does the work, and only ever sees
//! copies, never an address of the program.
//!
//! Names, fields and sizes follow d3dkmthk.h and d3dukmdt.h of
//! github.com/microsoft/libdxg (MIT). tests/drivers/nt/wddm_sizes.sh compares them.
use alloc::{vec, vec::Vec};

pub type Status = u32;
pub const SUCCESS: Status = 0;
pub const ACCESS_VIOLATION: Status = 0xc000_0005;
pub const INVALID_PARAMETER: Status = 0xc000_000d;
pub const BUFFER_TOO_SMALL: Status = 0xc000_0023;
pub const NOT_SUPPORTED: Status = 0xc000_00bb;

/// The longest private data of a driver that one call may carry.
pub const PRIVATE_LIMIT: u32 = 1 << 20;
/// MAX_ENUM_ADAPTERS
const ENUM_LIMIT: usize = 16;
/// D3DKMT_ADAPTERINFO, the same in both widths.
const INFO_BYTES: usize = 20;
/// D3DKMT_ESCAPE_DRIVERPRIVATE. The other types belong to Windows itself.
const DRIVER_PRIVATE: u32 = 0;
/// D3DDDI_ESCAPEFLAGS::VirtualMachineData, "cannot be set from user mode".
const FROM_GUEST: u32 = 0x20;

/// A function and the size of its structure for programs of 64 and 32 bits.
pub struct Call {
    pub name: &'static str,
    pub wide: u16,
    pub narrow: u16,
}
macro_rules! calls {
    ($($op:ident = $name:literal, $wide:literal, $narrow:literal;)*) => {
        /// Numbers that the library in the program and the kernel share. New ones go to the end.
        #[derive(Clone, Copy, Debug, PartialEq)]
        #[repr(u32)]
        pub enum Op { $($op),* }
        pub const CALLS: &[Call] = &[$(Call { name: $name, wide: $wide, narrow: $narrow }),*];
        impl Op {
            pub fn new(number: u32) -> Option<Self> {
                const ALL: &[Op] = &[$(Op::$op),*];
                ALL.get(number as usize).copied()
            }
        }
    };
}
calls! {
    OpenAdapterFromLuid = "D3DKMTOpenAdapterFromLuid", 12, 12;
    CloseAdapter = "D3DKMTCloseAdapter", 4, 4;
    EnumAdapters = "D3DKMTEnumAdapters", 324, 324;
    EnumAdapters2 = "D3DKMTEnumAdapters2", 16, 8;
    QueryAdapterInfo = "D3DKMTQueryAdapterInfo", 24, 16;
    Escape = "D3DKMTEscape", 32, 28;
    EnumAdapters3 = "D3DKMTEnumAdapters3", 24, 16;
    AcquireKeyedMutex = "D3DKMTAcquireKeyedMutex", 32, 32;
    AcquireKeyedMutex2 = "D3DKMTAcquireKeyedMutex2", 48, 40;
    ChangeSurfacePointer = "D3DKMTChangeSurfacePointer", 40, 24;
    ChangeVideoMemoryReservation = "D3DKMTChangeVideoMemoryReservation", 32, 32;
    CheckMonitorPowerState = "D3DKMTCheckMonitorPowerState", 8, 8;
    CheckMultiPlaneOverlaySupport2 = "D3DKMTCheckMultiPlaneOverlaySupport2", 32, 24;
    CheckSharedResourceAccess = "D3DKMTCheckSharedResourceAccess", 8, 8;
    CheckVidPnExclusiveOwnership = "D3DKMTCheckVidPnExclusiveOwnership", 8, 8;
    ConfigureSharedResource = "D3DKMTConfigureSharedResource", 32, 20;
    CreateAllocation = "D3DKMTCreateAllocation", 72, 44;
    CreateContext = "D3DKMTCreateContext", 96, 64;
    CreateContextVirtual = "D3DKMTCreateContextVirtual", 40, 32;
    CreateDevice = "D3DKMTCreateDevice", 64, 36;
    CreateHwQueue = "D3DKMTCreateHwQueue", 48, 40;
    CreateKeyedMutex = "D3DKMTCreateKeyedMutex", 16, 16;
    CreateKeyedMutex2 = "D3DKMTCreateKeyedMutex2", 32, 32;
    CreateOverlay = "D3DKMTCreateOverlay", 72, 56;
    CreatePagingQueue = "D3DKMTCreatePagingQueue", 32, 24;
    CreateSynchronizationObject = "D3DKMTCreateSynchronizationObject", 76, 76;
    CreateSynchronizationObject2 = "D3DKMTCreateSynchronizationObject2", 96, 96;
    DestroyAllocation = "D3DKMTDestroyAllocation", 24, 16;
    DestroyAllocation2 = "D3DKMTDestroyAllocation2", 24, 20;
    DestroyContext = "D3DKMTDestroyContext", 4, 4;
    DestroyDevice = "D3DKMTDestroyDevice", 4, 4;
    DestroyHwQueue = "D3DKMTDestroyHwQueue", 4, 4;
    DestroyKeyedMutex = "D3DKMTDestroyKeyedMutex", 4, 4;
    DestroyOverlay = "D3DKMTDestroyOverlay", 8, 8;
    DestroyPagingQueue = "D3DKMTDestroyPagingQueue", 4, 4;
    DestroySynchronizationObject = "D3DKMTDestroySynchronizationObject", 4, 4;
    Evict = "D3DKMTEvict", 32, 24;
    FlipOverlay = "D3DKMTFlipOverlay", 32, 20;
    FreeGpuVirtualAddress = "D3DKMTFreeGpuVirtualAddress", 24, 24;
    GetContextSchedulingPriority = "D3DKMTGetContextSchedulingPriority", 8, 8;
    GetDeviceState = "D3DKMTGetDeviceState", 56, 56;
    GetDisplayModeList = "D3DKMTGetDisplayModeList", 24, 16;
    GetMultisampleMethodList = "D3DKMTGetMultisampleMethodList", 40, 28;
    GetOverlayState = "D3DKMTGetOverlayState", 12, 12;
    GetPresentHistory = "D3DKMTGetPresentHistory", 32, 20;
    GetRuntimeData = "D3DKMTGetRuntimeData", 24, 16;
    GetScanLine = "D3DKMTGetScanLine", 16, 16;
    GetSharedPrimaryHandle = "D3DKMTGetSharedPrimaryHandle", 12, 12;
    InvalidateActiveVidPn = "D3DKMTInvalidateActiveVidPn", 24, 12;
    InvalidateCache = "D3DKMTInvalidateCache", 24, 16;
    Lock = "D3DKMTLock", 48, 40;
    Lock2 = "D3DKMTLock2", 24, 16;
    MakeResident = "D3DKMTMakeResident", 48, 40;
    MapGpuVirtualAddress = "D3DKMTMapGpuVirtualAddress", 104, 104;
    OpenAdapterFromDeviceName = "D3DKMTOpenAdapterFromDeviceName", 24, 16;
    OpenAdapterFromGdiDisplayName = "D3DKMTOpenAdapterFromGdiDisplayName", 80, 80;
    OpenKeyedMutex = "D3DKMTOpenKeyedMutex", 8, 8;
    OpenKeyedMutex2 = "D3DKMTOpenKeyedMutex2", 24, 16;
    OpenNtHandleFromName = "D3DKMTOpenNtHandleFromName", 24, 12;
    OpenResource = "D3DKMTOpenResource", 72, 44;
    OpenResourceFromNtHandle = "D3DKMTOpenResourceFromNtHandle", 104, 60;
    OpenSyncObjectFromNtHandle = "D3DKMTOpenSyncObjectFromNtHandle", 16, 8;
    OpenSyncObjectFromNtHandle2 = "D3DKMTOpenSyncObjectFromNtHandle2", 88, 80;
    OpenSyncObjectNtHandleFromName = "D3DKMTOpenSyncObjectNtHandleFromName", 24, 12;
    OpenSynchronizationObject = "D3DKMTOpenSynchronizationObject", 72, 72;
    PollDisplayChildren = "D3DKMTPollDisplayChildren", 8, 8;
    Present = "D3DKMTPresent", 1496, 1456;
    QueryAllocationResidency = "D3DKMTQueryAllocationResidency", 32, 20;
    QueryResourceInfo = "D3DKMTQueryResourceInfo", 32, 28;
    QueryResourceInfoFromNtHandle = "D3DKMTQueryResourceInfoFromNtHandle", 40, 28;
    QueryVideoMemoryInfo = "D3DKMTQueryVideoMemoryInfo", 56, 56;
    ReclaimAllocations2 = "D3DKMTReclaimAllocations2", 40, 32;
    RegisterTrimNotification = "D3DKMTRegisterTrimNotification", 40, 24;
    ReleaseKeyedMutex = "D3DKMTReleaseKeyedMutex", 24, 24;
    ReleaseKeyedMutex2 = "D3DKMTReleaseKeyedMutex2", 40, 32;
    Render = "D3DKMTRender", 368, 336;
    ReserveGpuVirtualAddress = "D3DKMTReserveGpuVirtualAddress", 72, 72;
    SetAllocationPriority = "D3DKMTSetAllocationPriority", 32, 20;
    SetContextInProcessSchedulingPriority = "D3DKMTSetContextInProcessSchedulingPriority", 8, 8;
    SetContextSchedulingPriority = "D3DKMTSetContextSchedulingPriority", 8, 8;
    SetDisplayMode = "D3DKMTSetDisplayMode", 28, 28;
    SetGammaRamp = "D3DKMTSetGammaRamp", 32, 20;
    SetQueuedLimit = "D3DKMTSetQueuedLimit", 16, 16;
    SetVidPnSourceOwner = "D3DKMTSetVidPnSourceOwner", 32, 16;
    SetVidPnSourceOwner1 = "D3DKMTSetVidPnSourceOwner1", 40, 20;
    SignalSynchronizationObject = "D3DKMTSignalSynchronizationObject", 140, 140;
    SignalSynchronizationObject2 = "D3DKMTSignalSynchronizationObject2", 464, 464;
    SignalSynchronizationObjectFromCpu = "D3DKMTSignalSynchronizationObjectFromCpu", 32, 20;
    SignalSynchronizationObjectFromGpu = "D3DKMTSignalSynchronizationObjectFromGpu", 80, 80;
    SignalSynchronizationObjectFromGpu2 = "D3DKMTSignalSynchronizationObjectFromGpu2", 96, 88;
    SubmitCommand = "D3DKMTSubmitCommand", 384, 368;
    SubmitCommandToHwQueue = "D3DKMTSubmitCommandToHwQueue", 56, 48;
    SubmitPresentToHwQueue = "D3DKMTSubmitPresentToHwQueue", 1504, 1464;
    SubmitSignalSyncObjectsToHwQueue = "D3DKMTSubmitSignalSyncObjectsToHwQueue", 40, 24;
    SubmitWaitForSyncObjectsToHwQueue = "D3DKMTSubmitWaitForSyncObjectsToHwQueue", 24, 16;
    Unlock = "D3DKMTUnlock", 16, 12;
    Unlock2 = "D3DKMTUnlock2", 8, 8;
    UnregisterTrimNotification = "D3DKMTUnregisterTrimNotification", 16, 8;
    UpdateGpuVirtualAddress = "D3DKMTUpdateGpuVirtualAddress", 56, 48;
    UpdateOverlay = "D3DKMTUpdateOverlay", 64, 52;
    WaitForSynchronizationObject = "D3DKMTWaitForSynchronizationObject", 136, 136;
    WaitForSynchronizationObject2 = "D3DKMTWaitForSynchronizationObject2", 200, 200;
    WaitForSynchronizationObjectFromCpu = "D3DKMTWaitForSynchronizationObjectFromCpu", 40, 24;
    WaitForSynchronizationObjectFromGpu = "D3DKMTWaitForSynchronizationObjectFromGpu", 80, 80;
    WaitForVerticalBlankEvent = "D3DKMTWaitForVerticalBlankEvent", 12, 12;
}

/// The memory of the calling program. Both fail for any part it may not use.
pub trait User {
    fn read(&self, at: u64, bytes: usize) -> Option<Vec<u8>>;
    fn write(&self, at: u64, data: &[u8]) -> bool;
}

/// Low part first, as in a LUID.
pub type Luid = [u32; 2];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Adapter {
    pub luid: Luid,
    /// Pictures it can show at the same time.
    pub sources: u32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Escape {
    pub adapter: u32,
    /// Zero if the driver does not name one, like the context.
    pub device: u32,
    pub context: u32,
    pub flags: u32,
}

/// The cards with a Windows driver, for one calling process. Handles belong to
/// that process, are never zero, and go when it ends.
pub trait Adapters {
    fn list(&self) -> Vec<Adapter>;
    fn open(&self, luid: Luid) -> Result<u32, Status>;
    fn close(&self, adapter: u32) -> Status;
    /// `kind` is a KMTQUERYADAPTERINFOTYPE. The answer replaces `data`.
    fn query(&self, adapter: u32, kind: u32, data: &mut [u8]) -> Status;
    /// Private data between the two halves of the driver. The provider decides
    /// who may do that.
    fn escape(&self, escape: Escape, data: &mut [u8]) -> Status;
}

/// Reads and writes the fields of a structure one after the other. Pointers
/// have 4 bytes in a 32-bit program and are aligned to their size.
struct Fields {
    data: Vec<u8>,
    next: usize,
    narrow: bool,
}
impl Fields {
    fn word(&mut self) -> u32 {
        let at = self.next;
        self.next += 4;
        u32::from_le_bytes([self.data[at], self.data[at + 1], self.data[at + 2], self.data[at + 3]])
    }
    fn pointer(&mut self) -> u64 {
        if self.narrow {
            return self.word() as u64;
        }
        self.next = self.next.next_multiple_of(8);
        self.word() as u64 | (self.word() as u64) << 32
    }
    fn set(&mut self, at: usize, word: u32) {
        self.data[at..at + 4].copy_from_slice(&word.to_le_bytes());
    }
}

/// Serves one call of a program. `at` is the address of its structure.
pub fn serve(op: Op, at: u64, narrow: bool, user: &impl User, cards: &impl Adapters) -> Status {
    if at == 0 {
        return INVALID_PARAMETER;
    }
    let call = &CALLS[op as usize];
    let Some(data) = user.read(at, if narrow { call.narrow } else { call.wide } as usize) else { return ACCESS_VIOLATION };
    let mut fields = Fields { data, next: 0, narrow };
    match op {
        Op::OpenAdapterFromLuid => {
            let luid = [fields.word(), fields.word()];
            match cards.open(luid) {
                Ok(adapter) => give(user, cards, at + 8, &adapter.to_le_bytes(), &[adapter]),
                Err(status) => status,
            }
        }
        Op::CloseAdapter => cards.close(fields.word()),
        Op::EnumAdapters => {
            let mut found = cards.list();
            found.truncate(ENUM_LIMIT);
            enumerate(&found, user, cards, at, at + 4)
        }
        Op::EnumAdapters2 | Op::EnumAdapters3 => {
            // The newer one starts with a filter that lets more kinds of cards in.
            // There are no such kinds here.
            let count_at = if op == Op::EnumAdapters3 { 8 } else { 0 };
            fields.next = count_at;
            let (room, to, count_at) = (fields.word(), fields.pointer(), at + count_at as u64);
            let found = cards.list();
            if to == 0 {
                // Only the number is asked for.
                return written(user.write(count_at, &(found.len() as u32).to_le_bytes()));
            }
            if found.len() > room as usize {
                return BUFFER_TOO_SMALL;
            }
            enumerate(&found, user, cards, count_at, to)
        }
        Op::QueryAdapterInfo => {
            let (adapter, kind, from, bytes) = (fields.word(), fields.word(), fields.pointer(), fields.word());
            if from == 0 || bytes == 0 {
                return INVALID_PARAMETER;
            }
            with_private(user, from, bytes, |data| cards.query(adapter, kind, data))
        }
        Op::Escape => {
            let (adapter, device, kind, flags) = (fields.word(), fields.word(), fields.word(), fields.word());
            let (from, bytes, context) = (fields.pointer(), fields.word(), fields.word());
            if flags & FROM_GUEST != 0 || (from == 0) != (bytes == 0) {
                return INVALID_PARAMETER;
            }
            if kind != DRIVER_PRIVATE {
                return NOT_SUPPORTED;
            }
            with_private(user, from, bytes, |data| cards.escape(Escape { adapter, device, context, flags }, data))
        }
        // Memory, jobs, fences and pictures of a card: known to drivers, not served yet.
        _ => NOT_SUPPORTED,
    }
}

fn written(done: bool) -> Status {
    if done { SUCCESS } else { ACCESS_VIOLATION }
}

/// Hands results to the program. If it cannot take them, it never learns about
/// the adapters that were opened for it, so they are closed again.
fn give(user: &impl User, cards: &impl Adapters, at: u64, data: &[u8], opened: &[u32]) -> Status {
    let done = user.write(at, data);
    if !done {
        for &adapter in opened {
            cards.close(adapter);
        }
    }
    written(done)
}

/// Opens each adapter, as Windows does, and lists it. All or none.
fn enumerate(found: &[Adapter], user: &impl User, cards: &impl Adapters, count_at: u64, to: u64) -> Status {
    let (mut opened, mut list) = (Vec::new(), Fields { data: vec![0; found.len() * INFO_BYTES], next: 0, narrow: false });
    for (i, adapter) in found.iter().enumerate() {
        match cards.open(adapter.luid) {
            Ok(handle) => {
                opened.push(handle);
                // The last field, bPrecisePresentRegionsPreferred, stays 0.
                for (field, word) in [handle, adapter.luid[0], adapter.luid[1], adapter.sources].into_iter().enumerate() {
                    list.set(i * INFO_BYTES + field * 4, word);
                }
            }
            Err(status) => {
                for handle in opened {
                    cards.close(handle);
                }
                return status;
            }
        }
    }
    // The number comes last, so it never promises more than the list has.
    match give(user, cards, to, &list.data, &opened) {
        SUCCESS => give(user, cards, count_at, &(found.len() as u32).to_le_bytes(), &opened),
        status => status,
    }
}

/// Lets `work` change a copy of the program's data. After an error the program
/// keeps what it had.
fn with_private(user: &impl User, at: u64, bytes: u32, work: impl FnOnce(&mut [u8]) -> Status) -> Status {
    if bytes > PRIVATE_LIMIT {
        return INVALID_PARAMETER;
    }
    let copy = if bytes == 0 { Some(Vec::new()) } else { user.read(at, bytes as usize) };
    let Some(mut data) = copy else { return ACCESS_VIOLATION };
    match work(&mut data) {
        SUCCESS if !data.is_empty() => written(user.write(at, &data)),
        status => status,
    }
}

/// While no Windows driver runs, there is no card here.
pub struct Nobody;
impl Adapters for Nobody {
    fn list(&self) -> Vec<Adapter> { Vec::new() }
    fn open(&self, _: Luid) -> Result<u32, Status> { Err(NOT_SUPPORTED) }
    fn close(&self, _: u32) -> Status { INVALID_PARAMETER }
    fn query(&self, _: u32, _: u32, _: &mut [u8]) -> Status { INVALID_PARAMETER }
    fn escape(&self, _: Escape, _: &mut [u8]) -> Status { NOT_SUPPORTED }
}
