//! NVIDIA GSP 570.144 RM control and allocation payloads. Queue adds the transport envelope
//! and RM client handle. Format references in docs/rdp-hardware.md.
use super::{put, read, Error, Queue};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Classes {
    pub usermode: u32,
    pub gpfifo: u32,
    pub nvenc: u32,
}

pub const fn classes(device: u16) -> Option<Classes> {
    match device {
        0x2684 => Some(Classes {
            usermode: 0xc561,
            gpfifo: 0xc56f,
            nvenc: 0xc9b7,
        }),
        0x2b85 => Some(Classes {
            usermode: 0xc761,
            gpfifo: 0xca6f,
            nvenc: 0xcfb7,
        }),
        _ => None,
    }
}

/// Handles in one kernel RM client. Channel and encoder are fresh, unused
/// names. The group is a new, empty TSG bound to this VASpace and engine.
/// The provider owns the remaining objects and the private workspace.
#[derive(Clone, Copy, Debug)]
pub struct Binding {
    pub vendor: u16,
    pub device: u16,
    pub instance: u8,
    pub device_handle: u32,
    pub subdevice: u32,
    pub group: u32,
    pub channel: u32,
    pub encoder: u32,
    pub context_share: u32,
    pub vaspace: u32,
    pub userd: u32,
    pub notifier: u32,
    pub workspace_va: u64,
}

const ENGINES: [u32; 4] = [0x1b, 0x1c, 0x1d, 0x3f];
const SCHEDULE: u32 = 0xa06f0103;
pub const ENTRIES: u32 = 64;
pub(super) const PUSH: usize = 0x1000;
pub const FENCE: usize = 0x2000;
pub(super) const RING_BYTES: usize = 0x3000;

impl Binding {
    fn validate(self, size: usize) -> Result<Classes, Error> {
        if self.vendor != 0x10de || self.instance as usize >= ENGINES.len() {
            return Err(Error::Unsupported);
        }
        let handles = [
            self.device_handle,
            self.subdevice,
            self.group,
            self.channel,
            self.encoder,
            self.context_share,
            self.vaspace,
            self.userd,
            self.notifier,
        ];
        if handles
            .iter()
            .enumerate()
            .any(|(i, h)| *h == 0 || handles[..i].contains(h))
            || self.workspace_va == 0
            || self.workspace_va & 4095 != 0
            || size < RING_BYTES
            || self
                .workspace_va
                .checked_add(size as u64)
                .filter(|v| *v <= 1 << 40)
                .is_none()
        {
            return Err(Error::Invalid);
        }
        classes(self.device).ok_or(Error::Unsupported)
    }
}

fn list<const N: usize>(
    q: &mut impl Queue,
    handle: u32,
    cmd: u32,
    required: &[u32],
) -> Result<(), Error> {
    let mut bytes = [0u8; N];
    q.control(handle, cmd, &mut bytes)?;
    let count = read(&bytes, 0) as usize;
    if count > N / 4 - 1 {
        return Err(Error::Device);
    }
    if required
        .iter()
        .any(|&value| !(0..count).any(|i| read(&bytes, 4 + 4 * i) == value))
    {
        return Err(Error::Unsupported);
    }
    Ok(())
}

/// RM can set up an engine channel independently of the picture class ABI.
/// Creation alone must never expose an encoder to clients.
pub struct Channel<Q: Queue> {
    pub(super) q: Q,
    pub(super) b: Binding,
    pub classes: Classes,
    pub caps: [u8; 4],
    pub(super) token: u32,
    stage: u8,
}

impl<Q: Queue> Channel<Q> {
    pub fn open(mut q: Q) -> Result<Self, Error> {
        let b = q.binding();
        let classes = b.validate(q.workspace().len())?;
        let engine = ENGINES[b.instance as usize];
        list::<404>(
            &mut q,
            b.device_handle,
            0x800292,
            &[classes.usermode, classes.gpfifo, classes.nvenc],
        )?;
        list::<340>(&mut q, b.subdevice, 0x20800170, &[engine])?;
        let mut query = [0u8; 8];
        put(&mut query, 4, b.instance as u32);
        q.control(b.device_handle, 0x801b02, &mut query)?;
        let mut caps = [0; 4];
        caps.copy_from_slice(&query[..4]);

        // NV_CHANNEL_ALLOC_PARAMS, 64-bit RM ABI. USERD starts at offset 0.
        let mut params = [0u8; 368];
        put(&mut params, 0, b.notifier);
        params[8..16].copy_from_slice(&b.workspace_va.to_le_bytes());
        put(&mut params, 16, ENTRIES);
        put(&mut params, 20, (1 << 6) | (1 << 7)); // delayed scheduling, deny physical CE
        put(&mut params, 24, b.context_share);
        put(&mut params, 28, b.vaspace);
        put(&mut params, 32, b.userd);
        put(&mut params, 128, engine);
        put(&mut params, 136, 1);
        q.workspace()[..RING_BYTES].fill(0);
        q.alloc(b.group, b.channel, classes.gpfifo, &mut params)?;
        let mut ch = Self {
            q,
            b,
            classes,
            caps,
            token: 0,
            stage: 1,
        };

        // NV_NVENC_ALLOCATION_PARAMETERS, bind exactly the probed instance.
        let mut nvenc = [0u8; 12];
        put(&mut nvenc, 0, 12);
        put(&mut nvenc, 8, b.instance as u32);
        ch.q.alloc(b.channel, b.encoder, classes.nvenc, &mut nvenc)?;
        ch.stage = 2;
        let mut token = [0u8; 4];
        ch.q.control(b.channel, 0xc36f0108, &mut token)?;
        ch.token = read(&token, 0);
        Ok(ch)
    }

    pub(super) fn schedule(&mut self) -> Result<(), Error> {
        self.stage = 3; // attempt a matching disable even if enable returns an error
        self.q.control(self.b.channel, SCHEDULE, &mut [1, 0, 0])
    }

    pub(super) fn quarantine(&mut self) {
        self.stage = 0;
        self.q.quarantine();
    }

    pub fn close(&mut self) -> Result<(), Error> {
        while self.stage != 0 {
            let result = match self.stage {
                3 => self.q.control(self.b.channel, SCHEDULE, &mut [0, 0, 0]),
                2 => self.q.free(self.b.encoder),
                _ => self.q.free(self.b.channel),
            };
            if let Err(e) = result {
                self.quarantine();
                return Err(e);
            }
            self.stage -= 1;
        }
        Ok(())
    }
}

impl<Q: Queue> Drop for Channel<Q> {
    fn drop(&mut self) {
        let _ = self.close();
    }
}
