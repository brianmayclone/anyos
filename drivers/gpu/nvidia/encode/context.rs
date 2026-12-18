//! Private GB202 graphics client. The PCI owner supplies a unique client
//! handle, reserved on this GSP until successful close or device recovery.
//! All other object handles live in the new client's private namespace.
use super::{put, Error, Ring, Transport, ALLOC, FREE};
use core::sync::atomic::{AtomicBool, Ordering};

#[derive(Clone, Copy)]
pub struct Handles {
    pub device: u32,
    pub subdevice: u32,
    pub vaspace: u32,
    pub group: u32,
    pub share: u32,
}

impl Handles {
    fn objects(self, client: u32) -> [u32; 6] {
        [
            client,
            self.device,
            self.subdevice,
            self.vaspace,
            self.group,
            self.share,
        ]
    }
}

pub struct Graphics<T: Ring> {
    transport: Transport<T>,
    handles: Handles,
    live: usize,
    lost: AtomicBool,
}

impl<T: Ring> Graphics<T> {
    /// R570.144 x86-64 ABI, physical GPU instance zero. Only for a fresh
    /// reserved client, after the firmware reports RM initialization done.
    pub fn open(transport: Transport<T>, handles: Handles) -> Result<Self, Error> {
        let client = transport.client;
        let ids = handles.objects(client);
        if ids
            .iter()
            .enumerate()
            .any(|(i, id)| matches!(*id, 0 | u32::MAX) || ids[..i].contains(id))
        {
            return Err(Error::Invalid);
        }
        let mut ctx = Self {
            transport,
            handles,
            live: 0,
            lost: AtomicBool::new(false),
        };
        // NV0000_ALLOC_PARAMETERS: kernel PID sentinel, 100-byte process
        // name and null OS-private pointer. Only NV01_ROOT is self-parented.
        let mut root = [0u8; 120];
        put(&mut root, 0, client);
        put(&mut root, 4, u32::MAX);
        ctx.transport
            .call(ALLOC, &[client, client, client, 0], 32, &mut root)?;
        ctx.live = 1;
        // NV0080_ALLOC_PARAMETERS. Share only with this same client.
        let mut device = [0u8; 56];
        put(&mut device, 4, client);
        ctx.transport
            .alloc(client, handles.device, 0x80, &mut device)?;
        ctx.live = 2;
        ctx.transport
            .alloc(handles.device, handles.subdevice, 0x2080, &mut [0; 4])?;
        ctx.live = 3;
        // New RM-managed FERMI_VASPACE_A. No inherited mappings or shared
        // external page tables. The mapping owner must bind all pins here.
        ctx.transport
            .alloc(handles.device, handles.vaspace, 0x90f1, &mut [0; 48])?;
        ctx.live = 4;
        // NV_CHANNEL_GROUP_ALLOCATION_PARAMETERS, graphics engine zero.
        let mut group = [0; 20];
        put(&mut group, 8, handles.vaspace);
        ctx.transport
            .alloc(handles.device, handles.group, 0xa06c, &mut group)?;
        ctx.live = 5;
        let mut share = [0; 12];
        put(&mut share, 0, handles.vaspace);
        put(&mut share, 4, 1); // asynchronous subcontext selected by RM
        ctx.transport
            .alloc(handles.group, handles.share, 0x9067, &mut share)?;
        ctx.live = 6;
        Ok(ctx)
    }

    pub fn handles(&self) -> Handles {
        self.handles
    }

    /// Scope the borrow to child object provisioning. The private channel
    /// must stop and release its children before the owner drops this client.
    pub fn client(&mut self) -> Option<&mut Transport<T>> {
        (self.live == 6 && !self.lost.load(Ordering::Acquire) && !self.transport.poisoned)
            .then_some(&mut self.transport)
    }

    /// Retain the namespace after an ambiguous hardware submission. This
    /// prevents Drop from freeing contexts that may still be in use.
    pub fn quarantine(&self) {
        self.lost.store(true, Ordering::Release);
    }

    pub fn unused(&self, id: u32) -> bool {
        !matches!(id, 0 | u32::MAX) && !self.handles.objects(self.transport.client).contains(&id)
    }

    pub fn close(&mut self) -> Result<(), Error> {
        let id = self.transport.client;
        let ids = self.handles.objects(id);
        while self.live != 0 {
            if self.lost.load(Ordering::Acquire) || self.transport.poisoned {
                return Err(Error::Closed);
            }
            let handle = ids[self.live - 1];
            if let Err(e) = self.transport.call(FREE, &[id, 0, handle], 16, &mut []) {
                self.quarantine();
                return Err(e);
            }
            self.live -= 1;
        }
        Ok(())
    }
}

impl<T: Ring> Drop for Graphics<T> {
    fn drop(&mut self) {
        let _ = self.close();
    }
}

impl<T: Ring> Graphics<T> {
    /// NV2080_CTRL_CMD_GR_GET_INFO_V2. Inline index/data pairs avoid any
    /// CPU pointers. Provision all physical slots, including fused-off TPCs.
    pub fn blackwell_tpcs(&mut self) -> Result<u32, Error> {
        let sub = self.handles.subdevice;
        let mut info = [0u8; 488];
        let keys = [0x0c, 0x14, 0x17, 0x20]; // SM revision, GPCs, TPC/GPC, SM/TPC
        put(&mut info, 0, keys.len() as u32);
        for (i, key) in keys.iter().enumerate() {
            put(&mut info, 4 + i * 8, *key);
        }
        self.client()
            .ok_or(Error::Closed)?
            .control(sub, 0x20801228, &mut info)?;
        if super::read(&info, 0) != 4
            || keys
                .iter()
                .enumerate()
                .any(|(i, k)| super::read(&info, 4 + 8 * i) != *k)
            || super::read(&info, 8) != 0x0a04
            || super::read(&info, 32) != 2
        {
            return Err(Error::Unsupported);
        }
        super::read(&info, 16)
            .checked_mul(super::read(&info, 24))
            .filter(|n| (1..=256).contains(n))
            .ok_or(Error::Unsupported)
    }
}
