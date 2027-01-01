// SPDX-License-Identifier: MIT
//! Optional video-only provider. Its synchronous calls must be independent
//! of the legacy provider allocator and must never retain a caller's pixels.
use super::{Api, Info, Source};
use core::{ffi::c_void, ptr::NonNull};

pub(super) const MODULE: &str = "video_gpu.so";

pub(super) struct Accelerated {
    api: &'static Api,
    handle: NonNull<c_void>,
    pub last: Option<u64>,
}

impl Accelerated {
    pub fn open(source: &Source, expected: &Info) -> Option<Self> {
        let module = dynlink::dl_open("/Libraries/Codecs/video_gpu.so")?;
        let entry = dynlink::dl_sym(&module, "anyos_video_gpu_api")?;
        // System-installed modules stay mapped for the process lifetime.
        let factory: extern "C" fn() -> *const Api = unsafe { core::mem::transmute(entry) };
        let ptr = factory();
        if ptr.is_null()
            || unsafe { (*ptr).version != 1 || (*ptr).size < core::mem::size_of::<Api>() as u32 }
        {
            return None;
        }
        let api = unsafe { &*ptr };
        let mut info = Info::default();
        let handle = NonNull::new((api.open)(source, &mut info))?;
        let session = Self {
            api,
            handle,
            last: None,
        };
        // The player has one clock and one pair of frame buffers throughout.
        (info.width == expected.width
            && info.height == expected.height
            && info.fps_milli == expected.fps_milli
            && info.duration_ms == expected.duration_ms)
            .then_some(session)
    }

    pub fn seek(&mut self, time: u64) -> bool {
        if (self.api.seek)(self.handle.as_ptr(), time) <= 0 {
            return false;
        }
        self.last = None;
        true
    }

    pub fn next(&mut self, pixels: &mut [u32]) -> Result<Option<u64>, ()> {
        let mut pts = 0;
        match (self.api.next)(
            self.handle.as_ptr(),
            pixels.as_mut_ptr(),
            pixels.len() as u64,
            &mut pts,
        ) {
            1 if self.last.is_none_or(|last| pts > last) => {
                self.last = Some(pts);
                Ok(self.last)
            }
            0 if self.last.is_some() => Ok(None),
            _ => Err(()),
        }
    }
}

impl Drop for Accelerated {
    fn drop(&mut self) {
        (self.api.close)(self.handle.as_ptr());
    }
}
