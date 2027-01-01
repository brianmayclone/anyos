// SPDX-License-Identifier: MIT
//! Layouts for work in the display driver interface for x64, after Microsoft's
//! public description of d3dkmddi.h. Plain data: addresses stay numbers here.

/// DXGKARG_CREATEPROCESS
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct CreateProcess {
    pub ours: u64,
    pub theirs: u64,
    pub flags: u32,
    pub pasid_count: u32,
    pub pasids: u64,
    pub worker: u64,
    pub name_length: u32,
    pub name: u64,
}

/// Where a list for the driver begins. An empty one is a null pointer there, but an
/// odd small number in Rust.
pub fn list<T>(list: &[T]) -> u64 {
    if list.is_empty() { 0 } else { list.as_ptr() as u64 }
}
/// The same for one that the driver may change
pub fn list_mut<T>(list: &mut [T]) -> u64 {
    if list.is_empty() { 0 } else { list.as_mut_ptr() as u64 }
}

/// DXGK_CREATEPROCESSFLAGS and DXGK_CREATEDEVICEFLAGS: the one that moves memory
pub const PROCESS_SYSTEM: u32 = 1 << 0;
pub const DEVICE_SYSTEM: u64 = 1 << 0;

/// DXGKARG_CREATEDEVICE
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct CreateDevice {
    /// Ours before the call, the driver's after it
    pub handle: u64,
    pub flags_or_info: u64,
    pub pasid: u32,
    pub process: u64,
}

pub const CONTEXT_SYSTEM: u32 = 1 << 0;
/// Made by the system, without the vendor's library
pub const CONTEXT_GDI: u32 = 1 << 1;
pub const CONTEXT_VIRTUAL: u32 = 1 << 2;

/// DXGKARG_CREATECONTEXT with DXGK_CONTEXTINFO at its end
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct CreateContext {
    pub handle: u64,
    pub node: u32,
    pub engines: u32,
    pub flags: u32,
    pub private: u64,
    pub private_bytes: u32,
    pub info: ContextInfo,
}

/// DXGK_CONTEXTINFO
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct ContextInfo {
    pub buffer_bytes: u32,
    pub buffer_segments: u32,
    pub private_bytes: u32,
    pub allocations: u32,
    pub patches: u32,
    pub reserved: u32,
    pub caps: u32,
    pub paging_node: u32,
}

pub const SUBMIT_PAGING: u32 = 1 << 0;
/// The driver acts as if the card did it, and the card does nothing.
pub const SUBMIT_IDLE: u32 = 1 << 3;
/// It was stopped before, and goes on.
pub const SUBMIT_AGAIN: u32 = 1 << 7;

/// DXGKARG_SUBMITCOMMANDVIRTUAL, for work of programs and of the system
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct SubmitVirtual {
    pub context: u64,
    pub address: u64,
    pub bytes: u32,
    pub private: u64,
    pub private_bytes: u32,
    pub program_private_bytes: u32,
    pub number: u32,
    pub source: u32,
    pub interval: u32,
    pub flags: u32,
    pub engine: u32,
    pub node: u32,
}

/// DXGKARG_PREEMPTCOMMAND
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Preempt {
    pub number: u32,
    pub node: u32,
    pub engine: u32,
    pub flags: u32,
}

/// What the driver reports about work, from DXGKARGCB_NOTIFY_INTERRUPT_DATA
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Notice {
    Done { number: u32, node: u32, engine: u32 },
    /// `request` is the number of the request to stop, `last` the work that was
    /// finished before.
    Stopped { request: u32, last: u32, node: u32, engine: u32 },
    Failed { number: u32, status: u32, node: u32, engine: u32 },
    /// It used an address that leads nowhere, or was not allowed to.
    PageFault { number: u32, fault: Fault, node: u32, engine: u32 },
}

/// What the card knows about a wrong address. What it does not know has all bits
/// set, and 0 as a stage.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fault {
    pub draw: u64,
    /// Of drawing, as in DXGK_RENDER_PIPELINE_STAGE
    pub stage: u32,
    /// In the table of what a shader uses
    pub slot: u32,
    /// DXGK_PAGE_FAULT_FLAGS
    pub flags: u32,
    pub address: u64,
}

impl Notice {
    /// The longest part of the data that is read
    pub const BYTES: usize = 56;

    /// None for reports about pictures and those that nothing here asked for.
    pub fn read(data: &[u8]) -> Option<Self> {
        let word = |at: usize| Some(u32::from_le_bytes(data.get(at..at + 4)?.try_into().ok()?));
        let long = |at: usize| Some(u64::from_le_bytes(data.get(at..at + 8)?.try_into().ok()?));
        // The union starts at 8, because some of its parts hold addresses.
        Some(match word(0)? {
            1 => Self::Done { number: word(8)?, node: word(12)?, engine: word(16)? },
            2 => Self::Stopped { request: word(8)?, last: word(12)?, node: word(16)?, engine: word(20)? },
            4 => Self::Failed { number: word(8)?, status: word(12)?, node: word(16)?, engine: word(20)? },
            9 => Self::PageFault {
                number: word(8)?,
                fault: Fault { draw: long(16)?, stage: word(24)?, slot: word(28)?, flags: word(32)?, address: long(40)? },
                node: word(48)?,
                engine: word(52)?,
            },
            _ => return None,
        })
    }
}
