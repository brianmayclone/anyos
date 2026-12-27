//! Runtime discovery of user-space video providers. No codec is linked into
//! this library. See codec.h for the stable provider ABI.
#![no_std]
extern crate alloc;
pub mod sound;
use alloc::sync::Arc;
use alloc::{boxed::Box, format, vec::Vec};
use anyos_std::fs;
use core::{
    ffi::c_void,
    ptr::NonNull,
    sync::atomic::{AtomicBool, AtomicU8, Ordering},
};

#[repr(C)]
#[derive(Default)]
struct Info {
    width: u32,
    height: u32,
    fps_milli: u32,
    reserved: u32,
    duration_ms: u64,
}

struct FileInput {
    file: Option<fs::File>,
    bytes: Option<Arc<Vec<u8>>>,
    offset: u64,
    streaming: bool,
}

#[repr(C)]
struct Source {
    user: *mut c_void,
    length: u64,
    read_at: extern "C" fn(*mut c_void, u64, *mut u8, i32) -> i32,
}

extern "C" fn read_at(ctx: *mut c_void, offset: u64, dst: *mut u8, count: i32) -> i32 {
    if ctx.is_null() || dst.is_null() || count <= 0 || offset > i32::MAX as u64 {
        return -1;
    }
    // Providers perform reads only inside a serialized call. FileInput lives
    // at a stable address until close has returned.
    let input = unsafe { &mut *ctx.cast::<FileInput>() };
    if let Some(data) = &input.bytes {
        let Some(tail) = data.get(offset as usize..) else {
            return -1;
        };
        if tail.is_empty() && input.streaming { return -2; }
        let n = tail.len().min(count as usize);
        unsafe { core::ptr::copy_nonoverlapping(tail.as_ptr(), dst, n) };
        return n as i32;
    }
    let Some(file) = input.file.as_ref() else {
        return -1;
    };
    let fd = file.fd();
    if input.offset != offset {
        if fs::lseek(fd, offset as i32, fs::SEEK_SET) != offset as u32 {
            return -1;
        }
        input.offset = offset;
    }
    let bytes = unsafe { core::slice::from_raw_parts_mut(dst, count as usize) };
    let got = fs::read(fd, bytes);
    if got > count as u32 {
        return -1;
    }
    input.offset += got as u64;
    got as i32
}

#[repr(C)]
struct Api {
    version: u32,
    size: u32,
    open: extern "C" fn(*const Source, *mut Info) -> *mut c_void,
    next: extern "C" fn(*mut c_void, *mut u32, u64, *mut u64) -> i32,
    seek: extern "C" fn(*mut c_void, u64) -> i32,
    close: extern "C" fn(*mut c_void),
}

// Read the extension only if the provider reports the full trailing size.
// Old video-only modules keep their original v1 ABI.
#[repr(C)]
struct AudioApi {
    video: Api,
    open_audio: extern "C" fn(*const Source) -> *mut c_void,
    next_pcm: extern "C" fn(*mut c_void, *mut i16, i32, *mut u64) -> i32,
}

pub struct AudioDecoder {
    decoder: Decoder,
    api: &'static AudioApi,
}

impl AudioDecoder {
    /// Use a separate open file description, even for muxed video.
    pub fn open(file: fs::File) -> Option<Self> {
        Self::wrap(Decoder::open_stream(file, true)?)
    }

    pub fn from_bytes(data: Arc<Vec<u8>>) -> Option<Self> {
        Self::wrap(Decoder::memory(data, true)?)
    }

    pub fn from_prefix(data: Arc<Vec<u8>>, length: usize) -> Option<Self> {
        Self::wrap(Decoder::prefix(data, length, true)?)
    }

    pub fn extend_prefix(&mut self, data: Arc<Vec<u8>>) -> bool {
        self.decoder.extend_prefix(data)
    }

    pub fn finish_prefix(&mut self) {
        self.decoder.finish_prefix();
    }

    fn wrap(decoder: Decoder) -> Option<Self> {
        let api = decoder.audio_api?;
        Some(Self { decoder, api })
    }

    pub fn seek_ms(&mut self, time: u64) -> bool {
        // Flushing at zero can leave codec startup padding (e.g. Opus
        // pre-skip) in the PCM stream on every repeat. Reopen complete
        // in-memory audio on the same provider to replay its initial trim.
        // Keep the old handle and its callback storage intact on failure.
        if time == 0 {
            if let Some(data) = self.decoder.input.bytes.as_ref()
                .filter(|data| data.len() as u64 == self.decoder.length)
            {
                let mut input = Box::new(FileInput {
                    file: None,
                    bytes: Some(data.clone()),
                    offset: 0,
                    streaming: false,
                });
                let source = Source {
                    user: core::ptr::from_mut(&mut *input).cast(),
                    length: self.decoder.length,
                    read_at,
                };
                let _guard = ProviderGuard::lock();
                let Some(handle) = NonNull::new((self.api.open_audio)(&source)) else {
                    return false;
                };
                (self.decoder.api.close)(self.decoder.handle.as_ptr());
                self.decoder.handle = handle;
                self.decoder.input = input;
                return true;
            }
        }
        self.decoder.seek_ms(time)
    }

    /// Interleaved 48 kHz stereo. Returns frame count and first frame PTS.
    pub fn next_pcm(&mut self, pcm: &mut [i16]) -> Result<Option<(usize, u64)>, ()> {
        let _guard = ProviderGuard::lock();
        let mut pts = 0;
        let capacity = (pcm.len() / 2).min(65536) as i32;
        let n = (self.api.next_pcm)(
            self.decoder.handle.as_ptr(),
            pcm.as_mut_ptr(),
            capacity,
            &mut pts,
        );
        match n {
            0 => Ok(None),
            n if n > 0 && n <= capacity => Ok(Some((n as usize, pts))),
            _ => Err(()),
        }
    }
}

impl sound::PcmSource for AudioDecoder {
    fn next_pcm(&mut self, pcm: &mut [i16]) -> Result<Option<(usize, u64)>, ()> {
        AudioDecoder::next_pcm(self, pcm)
    }
    fn seek_ms(&mut self, time: u64) -> bool {
        AudioDecoder::seek_ms(self, time)
    }
}

// A single-threaded decoder may also use per-library allocator state.
// Serialize entry points across decoders in the same process.
struct ProviderGuard;
static BUSY: AtomicBool = AtomicBool::new(false);
impl ProviderGuard {
    fn lock() -> Self {
        while BUSY
            .compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
            .is_err()
        {
            anyos_std::process::sleep(1);
        }
        Self
    }
}
impl Drop for ProviderGuard {
    fn drop(&mut self) {
        BUSY.store(false, Ordering::Release);
    }
}

/// Query the installed FFmpeg provider lazily. Modules stay mapped for this
/// process, so repeated MIME probes need no filesystem or loader calls.
pub fn supports_av1() -> bool {
    static STATE: AtomicU8 = AtomicU8::new(0);
    if STATE.load(Ordering::Acquire) == 0 {
        let _guard = ProviderGuard::lock();
        if STATE.load(Ordering::Relaxed) == 0 {
            let Some(module) = dynlink::dl_open("/Libraries/Codecs/ffmpeg.so") else {
                return false;
            };
            let available = dynlink::dl_sym(&module, "anyos_video_supports_av1")
                .is_some_and(|entry| {
                    let query: extern "C" fn() -> i32 = unsafe { core::mem::transmute(entry) };
                    query() == 1
                });
            STATE.store(if available { 2 } else { 1 }, Ordering::Release);
        }
    }
    STATE.load(Ordering::Acquire) == 2
}

pub struct Decoder {
    api: &'static Api,
    audio_api: Option<&'static AudioApi>,
    handle: NonNull<c_void>,
    info: Info,
    // Moving a Decoder must not invalidate the provider's callback context.
    input: Box<FileInput>,
    length: u64,
}
impl Decoder {
    pub fn open(file: fs::File) -> Option<Self> {
        Self::open_stream(file, false)
    }

    fn open_stream(file: fs::File, audio: bool) -> Option<Self> {
        let length = file.metadata().ok()?[1] as u64;
        if length == 0 || length > i32::MAX as u64 {
            return None;
        }
        if fs::lseek(file.fd(), 0, fs::SEEK_SET) != 0 {
            return None;
        }
        Self::open_input(
            FileInput {
                file: Some(file),
                bytes: None,
                offset: 0,
                streaming: false,
            },
            length,
            audio,
        )
    }

    pub fn from_bytes(data: Arc<Vec<u8>>) -> Option<Self> {
        Self::memory(data, false)
    }

    fn memory(data: Arc<Vec<u8>>, audio: bool) -> Option<Self> {
        let length = data.len();
        Self::prefix(data, length, audio)
    }

    /// The caller must bound decoding by the available packet timestamps.
    /// Length zero selects an unknown-length stream. Seek only within the
    /// buffered range, with decoder headroom. Call finish_prefix after
    /// the last extension to allow the decoder to drain the remaining frames.
    pub fn from_prefix(data: Arc<Vec<u8>>, length: usize) -> Option<Self> {
        Self::prefix(data, length, false)
    }

    pub fn extend_prefix(&mut self, data: Arc<Vec<u8>>) -> bool {
        let Some(old) = &self.input.bytes else { return false };
        if (!self.input.streaming && data.len() as u64 > self.length)
            || data.len() > i32::MAX as usize || !data.starts_with(old) {
            return false;
        }
        // Providers call read_at synchronously. Keep the FileInput allocation
        // stable and replace only the immutable snapshot between calls.
        self.input.bytes = Some(data);
        true
    }

    pub fn finish_prefix(&mut self) {
        self.input.streaming = false;
    }

    fn prefix(data: Arc<Vec<u8>>, length: usize, audio: bool) -> Option<Self> {
        let length = length as u64;
        if data.is_empty() || (length != 0 && data.len() as u64 > length) || data.len() > i32::MAX as usize || length > i32::MAX as u64 {
            return None;
        }
        Self::open_input(
            FileInput {
                file: None,
                bytes: Some(data),
                offset: 0,
                streaming: length == 0,
            },
            length,
            audio,
        )
    }

    fn open_input(input: FileInput, length: u64, audio: bool) -> Option<Self> {
        let mut input = Box::new(input);
        let source = Source {
            user: core::ptr::from_mut(&mut *input).cast(),
            length,
            read_at,
        };
        let _guard = ProviderGuard::lock();
        let dir = "/Libraries/Codecs";
        let Ok(entries) = anyos_std::fs::read_dir(dir) else {
            return None;
        };
        let mut providers: Vec<_> = entries
            .filter(|item| item.is_file() && item.name.ends_with(".so") && !item.name.contains('/'))
            .map(|item| item.name)
            .collect();
        providers.sort_unstable();
        for name in providers {
            let path = format!("{}/{}", dir, name);
            let Some(module) = dynlink::dl_open(&path) else {
                continue;
            };
            let Some(entry) = dynlink::dl_sym(&module, "anyos_video_api") else {
                continue;
            };
            // Only system-installed libraries are searched. As with other
            // anyOS .so files, mappings live until process exit.
            let factory: extern "C" fn() -> *const Api = unsafe { core::mem::transmute(entry) };
            let ptr = factory();
            if ptr.is_null()
                || unsafe {
                    (*ptr).version != 1 || (*ptr).size < core::mem::size_of::<Api>() as u32
                }
            {
                continue;
            }
            let api = unsafe { &*ptr };
            let mut info = Info::default();
            let mut audio_api = None;
            let raw = if audio {
                if api.size < core::mem::size_of::<AudioApi>() as u32 {
                    continue;
                }
                let ext = unsafe { &*ptr.cast::<AudioApi>() };
                audio_api = Some(ext);
                (ext.open_audio)(&source)
            } else {
                (api.open)(&source, &mut info)
            };
            let Some(handle) = NonNull::new(raw) else {
                continue;
            };
            if !audio
                && (info.width == 0
                    || info.height == 0
                    || info.fps_milli == 0
                    || u64::from(info.width) * u64::from(info.height) > 4096 * 2304)
            {
                (api.close)(handle.as_ptr());
                continue;
            }
            return Some(Self {
                api,
                audio_api,
                handle,
                info,
                input,
                length,
            });
        }
        None
    }
    pub fn width(&self) -> u32 {
        self.info.width
    }
    pub fn height(&self) -> u32 {
        self.info.height
    }
    pub fn fps_milli(&self) -> u32 {
        self.info.fps_milli
    }
    pub fn duration_ms(&self) -> u64 {
        self.info.duration_ms
    }
    pub fn seek_ms(&mut self, time: u64) -> bool {
        let _guard = ProviderGuard::lock();
        (self.api.seek)(self.handle.as_ptr(), time) != 0
    }
    pub fn next_frame(&mut self, pixels: &mut [u32]) -> Result<Option<u64>, ()> {
        if pixels.len() < self.width() as usize * self.height() as usize {
            return Err(());
        }
        let _guard = ProviderGuard::lock();
        let mut pts = 0;
        match (self.api.next)(
            self.handle.as_ptr(),
            pixels.as_mut_ptr(),
            pixels.len() as u64,
            &mut pts,
        ) {
            1 => Ok(Some(pts)),
            0 => Ok(None),
            _ => Err(()),
        }
    }
}
impl Drop for Decoder {
    fn drop(&mut self) {
        let _guard = ProviderGuard::lock();
        (self.api.close)(self.handle.as_ptr());
    }
}
