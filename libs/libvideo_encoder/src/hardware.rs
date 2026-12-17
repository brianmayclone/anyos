use super::{Caps, Error, Provider, Result, Size};
use alloc::vec::Vec;
use core::{
    ffi::c_void,
    mem, ptr,
    sync::atomic::{AtomicPtr, Ordering},
};
use libgpu_abi::video::VERSION;

static PROVIDER: AtomicPtr<Provider> = AtomicPtr::new(ptr::null_mut());

/// Install a trusted driver once. Registration alone does not grant
/// capabilities. Every open probes the device and allocates its own session.
///
/// # Safety
/// Functions must implement the Provider contract, be thread-safe across
/// contexts and remain loaded for the lifetime of this process.
pub unsafe fn register(provider: &'static Provider) -> Result<()> {
    if provider.version != VERSION || provider.size as usize != mem::size_of::<Provider>() {
        return Err(Error::Unsupported);
    }
    PROVIDER
        .compare_exchange(
            ptr::null_mut(),
            ptr::from_ref(provider).cast_mut(),
            Ordering::AcqRel,
            Ordering::Acquire,
        )
        .map(|_| ())
        .map_err(|_| Error::Device)
}

pub(super) struct Device {
    context: *mut c_void,
    provider: &'static Provider,
}

impl Drop for Device {
    fn drop(&mut self) {
        unsafe { (self.provider.close)(self.context) }
    }
}

impl Device {
    pub fn probe() -> Result<(&'static Provider, Caps)> {
        let provider =
            unsafe { PROVIDER.load(Ordering::Acquire).as_ref() }.ok_or(Error::Unsupported)?;
        let mut caps = Caps::default();
        if unsafe { (provider.query)(&mut caps) } != 0 || !caps.supports(16, 16) {
            return Err(Error::Unsupported);
        }
        Ok((provider, caps))
    }

    pub fn open(s: Size) -> Result<Self> {
        let (provider, caps) = Self::probe()?;
        let (w, h) = (s.coded_w as u32, s.coded_h as u32);
        if !caps.supports(w, h) {
            return Err(Error::Unsupported);
        }
        let context = unsafe { (provider.open)(w, h, 26) };
        if context.is_null() {
            return Err(Error::Device);
        }
        Ok(Self { context, provider })
    }

    pub fn encode(
        &mut self,
        s: Size,
        rgb: &[u32],
        stride: usize,
        key: bool,
        out: &mut Vec<u8>,
    ) -> Result<bool> {
        let mut written = 0;
        let rc = unsafe {
            (self.provider.encode)(
                self.context,
                rgb.as_ptr(),
                s.w as u32,
                s.h as u32,
                stride,
                key as u32,
                out.as_mut_ptr(),
                out.capacity(),
                &mut written,
            )
        };
        if rc != 0 || written == 0 || written > out.capacity() {
            return Err(Error::Device);
        }
        // The trusted driver initializes exactly the bytes reported.
        unsafe {
            out.set_len(written);
        }
        inspect(out, key)
    }
}

fn inspect(bytes: &[u8], key: bool) -> Result<bool> {
    let (mut sps, mut pps) = (false, false);
    if !bytes.starts_with(&[0, 0, 0, 1]) && !bytes.starts_with(&[0, 0, 1]) {
        return Err(Error::Bitstream);
    }
    // At least one RBSP byte must follow each NAL header.
    for v in bytes.windows(5) {
        if v[..3] != [0, 0, 1] {
            continue;
        }
        if v[3] & 0x80 != 0 {
            return Err(Error::Bitstream);
        }
        match v[3] & 31 {
            7 => sps = true,
            8 if sps => pps = true,
            5 if sps && pps => return Ok(true),
            1 if !key => return Ok(false),
            1 | 5 => break,
            _ => (),
        }
    }
    Err(Error::Bitstream)
}
