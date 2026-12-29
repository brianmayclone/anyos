// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT

//! Audio playback API.
//!
//! Provides functions to write PCM audio data, control volume, and play WAV files.
//! Audio output is 48 kHz, 16-bit signed stereo (native AC'97 format).

use crate::raw::*;

/// Write raw PCM data to the audio output.
///
/// `data` must contain 16-bit signed little-endian stereo samples at 48 kHz
/// (4 bytes per sample frame). Returns number of bytes accepted.
pub fn audio_write(pcm_data: &[u8]) -> u32 {
    syscall2(
        SYS_AUDIO_WRITE,
        pcm_data.as_ptr() as u64,
        pcm_data.len() as u64,
    )
}

/// Stop this process's playback without interrupting other applications.
pub fn audio_stop() {
    syscall2(SYS_AUDIO_CTL, 0, 0);
}

/// Set master volume (0 = mute, 100 = max).
pub fn audio_set_volume(vol: u8) {
    syscall2(SYS_AUDIO_CTL, 1, vol as u64);
}

/// Get current master volume (0-100).
pub fn audio_get_volume() -> u8 {
    syscall2(SYS_AUDIO_CTL, 2, 0) as u8
}

/// Check if audio playback is active.
pub fn audio_is_playing() -> bool {
    syscall2(SYS_AUDIO_CTL, 3, 0) != 0
}

/// Check if audio hardware is available.
pub fn audio_is_available() -> bool {
    syscall2(SYS_AUDIO_CTL, 4, 0) == 1
}

/// Input level, including software gain for USB. Changing the level does not
/// route samples, enable recording or grant permission to capture audio.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum InputSource {
    Microphone,
    LineIn,
}

pub fn input_gain(level: Option<u8>) -> Option<(InputSource, u8)> {
    let v = match level {
        Some(n) => syscall2(SYS_AUDIO_CTL, 10, n.min(100) as u64),
        None => syscall2(SYS_AUDIO_CTL, 9, 0),
    };
    let kind = match v >> 8 {
        1 => InputSource::Microphone,
        2 => InputSource::LineIn,
        _ => return None,
    };
    (v as u8 <= 100).then_some((kind, v as u8))
}

/// Frames still queued for the caller, including the shared DMA pipeline.
/// On older kernels, fall back to the global busy indication.
pub fn audio_pending_frames() -> u32 {
    match syscall2(SYS_AUDIO_CTL, 5, 0) {
        u32::MAX => u32::from(audio_is_playing()),
        frames => frames,
    }
}

/// Maximum simultaneous application playback streams.
pub const MIXER_SLOTS: u32 = 16;

/// Return the process and software gain for a slot belonging to this user.
/// Inactive and other users' slots are indistinguishable.
pub fn mixer_stream(slot: u32) -> Option<(u32, u8)> {
    let pid = syscall2(SYS_AUDIO_CTL, 6, slot as u64);
    if pid == 0 || pid == u32::MAX { return None; }
    let gain = syscall2(SYS_AUDIO_CTL, 7, pid as u64);
    (gain <= 100).then_some((pid, gain as u8))
}

/// Adjust one application by PID, so a recycled slot cannot target a new app.
pub fn mixer_set_gain(pid: u32, percent: u8) -> bool {
    percent <= 100 && syscall3(SYS_AUDIO_CTL, 8, pid as u64, percent as u64) == percent as u32
}

const OUTPUT_RATE: u64 = 48_000;
const BLOCK_BYTES: usize = 16 * 1024;

/// Queue a PCM WAV (8/16-bit, mono/stereo). Waits for free output space
/// but returns once the final block is queued. Poll audio_pending_frames to drain.
pub fn play_wav(data: &[u8]) -> Result<(), &'static str> {
    play_parsed_wav(&parse_wav(data)?)
}

/// Try native WAV playback before using another decoder. Only parser rejection
/// returns Ok(false), before any output. An error may follow partial playback
/// and must not trigger a retry from the beginning.
pub fn try_play_wav(data: &[u8]) -> Result<bool, &'static str> {
    let Ok(wav) = parse_wav(data) else {
        return Ok(false);
    };
    play_parsed_wav(&wav)?;
    Ok(true)
}

fn play_parsed_wav(wav: &WavInfo<'_>) -> Result<(), &'static str> {
    if !audio_is_available() {
        return Err("No audio device available");
    }
    if wav.sample_rate == OUTPUT_RATE as u32 && wav.channels == 2 && wav.bits_per_sample == 16 {
        for block in wav.pcm_data.chunks(BLOCK_BYTES) {
            write_all(block)?;
        }
        Ok(())
    } else {
        convert_wav(wav)
    }
}

/// Queue interleaved 48 kHz stereo samples. Waits for free output space.
pub fn play_pcm(samples: &[i16]) -> Result<(), &'static str> {
    let frames = &samples[..samples.len() & !1];
    // The output format is little-endian i16, the layout of the slice.
    write_all(unsafe { core::slice::from_raw_parts(frames.as_ptr().cast(), frames.len() * 2) })
}

// Never sleep with a kernel or driver lock held. A partial write consumes
// exactly the accepted prefix, and only a lack of progress times out.
fn write_all(mut data: &[u8]) -> Result<(), &'static str> {
    let mut last_progress = crate::sys::uptime_ms();
    while !data.is_empty() {
        let n = audio_write(data) as usize;
        if n == 0 {
            if crate::sys::uptime_ms().wrapping_sub(last_progress) >= 2000 {
                return Err("Audio output stalled");
            }
            crate::process::sleep(5);
        } else if n > data.len() || n % 4 != 0 {
            return Err("Invalid audio write result");
        } else {
            data = &data[n..];
            last_progress = crate::sys::uptime_ms();
        }
    }
    Ok(())
}

struct WavInfo<'a> {
    channels: u16,
    sample_rate: u32,
    bits_per_sample: u16,
    pcm_data: &'a [u8],
}

fn parse_wav(data: &[u8]) -> Result<WavInfo<'_>, &'static str> {
    if data.len() < 44 {
        return Err("WAV too short");
    }

    // RIFF header
    if &data[0..4] != b"RIFF" || &data[8..12] != b"WAVE" {
        return Err("Not a WAV file");
    }

    let mut pos = 12;
    let mut format = None;
    while pos + 8 <= data.len() {
        let id = &data[pos..pos + 4];
        let size = u32::from_le_bytes(data[pos + 4..pos + 8].try_into().unwrap()) as usize;
        pos += 8;
        let chunk = data[pos..].get(..size).ok_or("Truncated WAV chunk")?;
        if id == b"fmt " {
            if size < 16 {
                return Err("Invalid fmt chunk");
            }
            if u16::from_le_bytes([chunk[0], chunk[1]]) != 1 {
                return Err("Not PCM format");
            }
            let channels = u16::from_le_bytes([chunk[2], chunk[3]]);
            let sample_rate = u32::from_le_bytes(chunk[4..8].try_into().unwrap());
            let bits = u16::from_le_bytes([chunk[14], chunk[15]]);
            if !(1..=2).contains(&channels) {
                return Err("Unsupported channel count");
            }
            if bits != 8 && bits != 16 {
                return Err("Unsupported bit depth");
            }
            if sample_rate == 0 {
                return Err("Invalid sample rate");
            }
            format = Some((channels, sample_rate, bits));
        } else if id == b"data" {
            let (channels, sample_rate, bits_per_sample) = format.ok_or("No fmt chunk")?;
            if chunk.is_empty() {
                return Err("No audio data");
            }
            if chunk.len() % (channels * bits_per_sample / 8) as usize != 0 {
                return Err("Incomplete PCM frame");
            }
            return Ok(WavInfo {
                channels,
                sample_rate,
                bits_per_sample,
                pcm_data: chunk,
            });
        }
        pos += size + (size & 1); // RIFF chunks are word-aligned
    }
    Err("No data chunk")
}

/// Linear interpolation, with one continuous rational phase across blocks.
/// Memory stays bounded even for a long clip or a very low source rate.
fn convert_wav(wav: &WavInfo) -> Result<(), &'static str> {
    let width = (wav.bits_per_sample / 8) as usize;
    let stride = width * wav.channels as usize;
    let frames = wav.pcm_data.len() / stride;
    let end = frames as u64 * OUTPUT_RATE;
    let sample = |frame: usize, channel: usize| -> i32 {
        let offset = frame * stride + channel * width;
        if width == 1 {
            (wav.pcm_data[offset] as i32 - 128) << 8
        } else {
            i16::from_le_bytes([wav.pcm_data[offset], wav.pcm_data[offset + 1]]) as i32
        }
    };
    let mut out = [0u8; BLOCK_BYTES];
    let mut phase = 0u64;
    while phase < end {
        let mut len = 0;
        while phase < end && len < out.len() {
            let i = (phase / OUTPUT_RATE) as usize;
            let next = (i + 1).min(frames - 1);
            let weight = (phase % OUTPUT_RATE) as i32;
            let interpolate = |ch| {
                let sum = sample(i, ch) * (OUTPUT_RATE as i32 - weight) + sample(next, ch) * weight;
                (sum / OUTPUT_RATE as i32) as i16
            };
            let left = interpolate(0);
            let right = if wav.channels == 1 {
                left
            } else {
                interpolate(1)
            };
            out[len..len + 2].copy_from_slice(&left.to_le_bytes());
            out[len + 2..len + 4].copy_from_slice(&right.to_le_bytes());
            phase += wav.sample_rate as u64;
            len += 4;
        }
        write_all(&out[..len])?;
    }
    Ok(())
}

/// For whom a program asks the user. The question names the file that runs, so
/// a program cannot choose what it says. Only the hosts of programs of other
/// systems can ask for one of those, for everybody else this changes nothing.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Asker<'a> {
    Myself,
    /// The process of a macOS program
    Process(u32),
    /// The path of a Linux program inside of Linux, or name and package of an
    /// Android app with a line break between them
    Named(&'a str),
}

impl Asker<'_> {
    pub(crate) fn words(self) -> (u64, u64) {
        match self {
            Asker::Myself => (0, 0),
            Asker::Process(tid) => (tid as u64, 0),
            Asker::Named(text) => (text.as_ptr() as u64, text.len() as u64),
        }
    }
}

/// Ask for a single recording session on the calling thread. The desktop
/// user must allow it before the first samples are available.
pub fn request_capture() -> bool {
    request_capture_for(Asker::Myself)
}

pub fn request_capture_for(asker: Asker) -> bool {
    let (text, length) = asker.words();
    syscall3(SYS_AUDIO_CTL, 11, text, length) == 0
}

/// PCM S16LE stereo, 48 kHz. Pending consent or an empty ring returns
/// Some(0). Denied, revoked, timed out or unavailable returns None.
pub fn read_capture(out: &mut [u8]) -> Option<usize> {
    let n = syscall3(SYS_AUDIO_CTL, 12, out.as_mut_ptr() as u64, out.len().min(4096) as u64);
    (n != u32::MAX).then_some(n as usize)
}

pub fn stop_capture() {
    syscall2(SYS_AUDIO_CTL, 13, 0);
}

/// How a recording ended.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Recorded {
    /// No longer wanted.
    Done,
    /// Refused, ended by the user, or the microphone is gone.
    Refused,
    /// There is no microphone, or another program records.
    Unavailable,
}

/// Record on this thread. The desktop asks the user and names this program.
/// `heard` gets PCM S16LE stereo, 48 kHz, once the user has allowed it.
pub fn record(wanted: impl Fn() -> bool, heard: impl FnMut(&[u8])) -> Recorded {
    record_for(Asker::Myself, wanted, heard)
}

pub fn record_for(asker: Asker, wanted: impl Fn() -> bool, mut heard: impl FnMut(&[u8])) -> Recorded {
    if !request_capture_for(asker) {
        return Recorded::Unavailable;
    }
    let mut sound = [0; 4096];
    while wanted() {
        match read_capture(&mut sound) {
            None => return Recorded::Refused,
            Some(0) => crate::process::sleep(5),
            Some(n) => heard(&sound[..n]),
        }
    }
    stop_capture();
    Recorded::Done
}

/// Desktop monitor protocol. The kernel binds this to the foreground
/// session and the compositor's chosen audiomon thread and address space.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct CaptureRequest {
    pub id: u32,
    pub tid: u32,
    pub name: [u8; 32],
    /// Where the program is, empty for what administrators have installed
    pub place: [u8; 88],
    pub active: bool,
    pub source: CaptureSource,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum CaptureSource {
    Microphone,
    Camera,
    Screen,
    /// What all programs play
    Sound,
}

pub fn capture_requests() -> [Option<CaptureRequest>; 4] {
    use CaptureSource::*;
    [(40, Microphone), (41, Camera), (42, Screen), (43, Sound)].map(|(place, source)| {
        let mut b = [0u8; 128];
        let status = syscall3(SYS_AUDIO_CTL, 14, b.as_mut_ptr() as u64, place);
        if !(1..=8).contains(&status) {
            return None;
        }
        Some(CaptureRequest {
            id: u32::from_le_bytes(b[0..4].try_into().ok()?),
            tid: u32::from_le_bytes(b[4..8].try_into().ok()?),
            name: b[8..40].try_into().ok()?,
            place: b[40..].try_into().ok()?,
            active: status % 2 == 0,
            source,
        })
    })
}

pub fn decide_capture(id: u32, allow: bool) -> bool {
    syscall3(SYS_AUDIO_CTL, 15, id as u64, allow as u64) == 0
}

/// A virtual machine wants a USB device for itself. The same monitor of the
/// desktop answers this.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct UsbRequest {
    pub id: u32,
    pub tid: u32,
    pub program: [u8; 32],
    pub device: [u8; 48],
}

pub fn usb_request() -> Option<UsbRequest> {
    let mut b = [0u8; 88];
    if syscall3(SYS_AUDIO_CTL, 23, b.as_mut_ptr() as u64, 88) != 88 {
        return None;
    }
    Some(UsbRequest {
        id: u32::from_le_bytes(b[0..4].try_into().ok()?),
        tid: u32::from_le_bytes(b[4..8].try_into().ok()?),
        program: b[8..40].try_into().ok()?,
        device: b[40..].try_into().ok()?,
    })
}

/// Name of a device that came back from a virtual machine but does not answer.
/// It has to be plugged in anew. Every device is told once.
pub fn usb_lost() -> Option<[u8; 48]> {
    let mut name = [0u8; 48];
    (syscall3(SYS_AUDIO_CTL, 25, name.as_mut_ptr() as u64, 48) == 48).then_some(name)
}

pub fn decide_usb(id: u32, allow: bool) -> bool {
    syscall3(SYS_AUDIO_CTL, 24, id as u64, allow as u64) == 0
}

/// Only the active compositor may register its trusted audio monitor.
pub fn bind_capture_monitor(tid: u32) -> bool {
    syscall2(SYS_AUDIO_CTL, 16, tid as u64) == 0
}


/// Only the compositor-bound capture monitor may confirm publication.
pub fn capture_indicator_visible(id: u32) -> bool {
    syscall2(SYS_AUDIO_CTL, 17, id as u64) == 0
}

/// Compatibility alias for existing camera clients.
pub use capture_indicator_visible as camera_indicator_visible;
