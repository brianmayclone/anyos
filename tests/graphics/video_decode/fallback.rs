// SPDX-License-Identifier: MIT
//! Guest probe for libvideo with the model provider and the system FFmpeg codec.
#![no_std]
#![no_main]

use alloc::{sync::Arc, vec, vec::Vec};
use anyos_std::{fs, println, process};
use core::task::Poll;
use libvideo::Decoder;
anyos_std::entry!(main);

const CLIP: &str = "/v0";
const FRAMES: usize = 25;
const PIXELS: usize = 320 * 240;
const MODEL: u32 = 0xff123456;
type Result<T> = core::result::Result<T, &'static str>;

struct Model {
    mode: extern "C" fn(i32),
    counts: extern "C" fn() -> u32,
}

impl Model {
    fn load() -> Result<Self> {
        let module = dynlink::dl_open("/Libraries/Codecs/video_gpu.so").ok_or("model load")?;
        let mode = dynlink::dl_sym(&module, "model_mode").ok_or("model_mode")?;
        let counts = dynlink::dl_sym(&module, "model_counts").ok_or("model_counts")?;
        // The overlay supplies fallback.c with these exact C signatures.
        // dynlink keeps the module mapped until process exit.
        unsafe {
            Ok(Self {
                mode: core::mem::transmute(mode),
                counts: core::mem::transmute(counts),
            })
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Source {
    File,
    Bytes,
    Prefix,
    Streaming,
}

impl Source {
    fn open(self, clip: &str, bytes: &Arc<Vec<u8>>) -> Result<Decoder> {
        match self {
            Self::File => Decoder::open(fs::File::open(clip).map_err(|_| "file open")?),
            Self::Bytes => Decoder::from_bytes(bytes.clone()),
            Self::Prefix => Decoder::from_prefix(bytes.clone(), bytes.len()),
            Self::Streaming => Decoder::from_prefix(bytes.clone(), 0),
        }
        .ok_or("decoder open")
    }
}

// One fingerprint per frame keeps guest memory bounded even across many opens.
fn fingerprint(pixels: &[u32]) -> u64 {
    pixels.iter().fold(0xcbf29ce484222325u64, |hash, &pixel| {
        (hash ^ u64::from(pixel)).wrapping_mul(0x100000001b3)
    })
}

fn check(
    model: &Model,
    source: Source,
    mode: i32,
    bytes: &Arc<Vec<u8>>,
    reference: &mut [u64; FRAMES],
    pixels: &mut [u32],
) -> Result<()> {
    (model.mode)(mode);
    let mut decoder = source.open(CLIP, bytes)?;
    if source == Source::Streaming {
        // All bytes are present, but the length was unknown at open time.
        // Only FFmpeg may touch this input, even after the caller signals EOF.
        decoder.finish_prefix();
    }
    if (decoder.width(), decoder.height(), decoder.fps_milli()) != (320, 240, 25_000) {
        return Err("wrong video metadata");
    }
    if mode == 4 && !decoder.seek_ms(0) {
        return Err("fallback seek");
    }
    if mode == 6 && !decoder.seek_ms(960) {
        return Err("model seek");
    }
    if mode == 7 {
        if decoder.next_frame(pixels) != Ok(Some(1))
            || decoder.next_frame(pixels) != Ok(Some(41))
            || decoder.next_frame(pixels) != Err(())
            || decoder.next_frame(pixels) != Err(())
            || !decoder.seek_ms(0)
        {
            return Err("lost anchor must require a successful seek");
        }
    }
    let frames = if mode == 5 { 2 } else { FRAMES };
    let start = if mode == 6 { 24 } else { 0 };
    for frame in start..frames {
        pixels.fill(0);
        let pts = decoder.next_frame(pixels).map_err(|_| "next failed")?;
        if pts != Some(frame as u64 * 40) {
            println!("VIDEO frame={} pts={:?}", frame, pts);
            return Err("missing or misplaced frame");
        }
        if matches!(mode, 3 | 5) && frame < 2 {
            if !pixels.iter().all(|&pixel| pixel == MODEL) {
                return Err("missing model frame");
            }
        } else {
            let hash = fingerprint(pixels);
            if source == Source::File && mode == 0 {
                reference[frame] = hash;
            } else if reference[frame] != hash {
                println!("VIDEO frame={} differs from FFmpeg", frame);
                return Err("pixel mismatch");
            }
        }
    }
    if decoder.next_frame(pixels) != Ok(None) {
        return Err("expected EOF");
    }
    drop(decoder);
    // open + 100*next + 10_000*close + 1_000_000*seek, including the EOF read.
    let expected = match (source, mode) {
        (Source::Streaming, _) => 0,
        (_, 0) => 1,
        (_, 1) => 10_001,
        (_, 2) => 10_101,
        (_, 3 | 5 | 7) => 10_301,
        (_, 4) => 1_010_001,
        (_, 6) => 1_010_101,
        _ => return Err("unknown mode"),
    };
    let got = (model.counts)();
    if got != expected {
        println!("VIDEO calls={} expected={}", got, expected);
        return Err("provider calls");
    }
    Ok(())
}

// /v2 has a single GOP. Recovery must replay more than the old 256-frame
// limit without presenting any of the pictures that have already been shown.
fn long_gop(model: &Model, pixels: &mut [u32]) -> Result<()> {
    const TOTAL: usize = 300;
    const SWITCH: usize = 280;
    let mut head = [(0u64, 0u64); 20];
    let mut tail = [(0u64, 0u64); TOTAL - SWITCH];
    for mode in [0, 8] {
        (model.mode)(mode);
        let file = fs::File::open("/v2").map_err(|_| "long GOP file")?;
        let mut decoder = Decoder::open(file).ok_or("long GOP decoder")?;
        if (
            decoder.width(),
            decoder.height(),
            decoder.fps_milli(),
            decoder.duration_ms(),
        ) != (320, 240, 60_000, 5000)
        {
            return Err("long GOP metadata");
        }
        let mut pending = 0;
        for frame in 0..TOTAL {
            let pts = loop {
                pixels.fill(0);
                match decoder.poll_frame(pixels).map_err(|_| "long GOP decode")? {
                    Poll::Ready(Some(pts)) => break pts,
                    Poll::Ready(None) => return Err("early long GOP EOF"),
                    Poll::Pending => {
                        pending += 1;
                        // One yield after seek, then at most one per replayed frame.
                        if mode != 8 || frame != SWITCH || pending > SWITCH + 1 {
                            return Err("unexpected or unbounded long GOP replay");
                        }
                    }
                }
            };
            if pts != (frame as u64 * 1000 + 30) / 60 {
                println!("VIDEO long GOP mode={} frame={} pts={}", mode, frame, pts);
                return Err("long GOP timestamp");
            }
            if mode == 0 && frame < head.len() {
                head[frame] = (pts, fingerprint(pixels));
            }
            if frame >= SWITCH {
                let actual = (pts, fingerprint(pixels));
                if mode == 0 {
                    tail[frame - SWITCH] = actual;
                } else if tail[frame - SWITCH] != actual {
                    return Err("long GOP software frame mismatch");
                }
            } else if mode == 8 && !pixels.iter().all(|&pixel| pixel == MODEL) {
                return Err("long GOP missing model frame");
            }
        }
        if decoder.poll_frame(pixels) != Ok(Poll::Ready(None)) {
            return Err("long GOP expected EOF");
        }
        drop(decoder);
        let expected = if mode == 0 { 1 } else { 1 + 281 * 100 + 10_000 };
        if (model.counts)() != expected {
            return Err("long GOP provider calls");
        }
        if mode == 8 {
            if pending < 1 + SWITCH / 16 {
                return Err("long GOP replay did not yield");
            }
            println!("VIDEO long GOP pending={} matched={}", pending, tail.len());
        }
    }
    // Interrupt recovery after FFmpeg has already decoded one batch. A seek
    // must discard the previous anchor and must not reopen the failed provider.
    (model.mode)(8);
    let file = fs::File::open("/v2").map_err(|_| "replay seek file")?;
    let mut decoder = Decoder::open(file).ok_or("replay seek open")?;
    for frame in 0..SWITCH {
        let expected = (frame as u64 * 1000 + 30) / 60;
        if decoder.poll_frame(pixels) != Ok(Poll::Ready(Some(expected))) {
            return Err("replay seek model timeline");
        }
    }
    // First yield follows provider loss, second follows partial replay.
    for _ in 0..2 {
        if decoder.poll_frame(pixels) != Ok(Poll::Pending) {
            return Err("replay seek expected pending");
        }
    }
    if !decoder.seek_ms(0) {
        return Err("replay seek failed");
    }
    for (pts, hash) in head {
        pixels.fill(0);
        if decoder.poll_frame(pixels) != Ok(Poll::Ready(Some(pts))) || fingerprint(pixels) != hash {
            return Err("stale frame after replay seek");
        }
    }
    drop(decoder);
    if (model.counts)() != 1 + (SWITCH as u32 + 1) * 100 + 10_000 {
        return Err("replay seek provider calls");
    }
    println!("VIDEO replay seek matched={}", head.len());
    Ok(())
}

fn small_hevc(model: &Model, pixels: &mut [u32]) -> Result<()> {
    let bytes = Arc::new(fs::read_to_vec("/v3").map_err(|_| "read small HEVC")?);
    let pixels = &mut pixels[..128 * 96];
    let mut reference = [(0u64, 0u64); FRAMES];
    for source in [Source::Streaming, Source::File, Source::Bytes] {
        (model.mode)(0);
        let mut decoder = source.open("/v3", &bytes)?;
        if source == Source::Streaming {
            decoder.finish_prefix();
        }
        // The streaming provider reports no duration when opened without a length.
        let duration = if source == Source::Streaming { 0 } else { 1000 };
        if (
            decoder.width(),
            decoder.height(),
            decoder.fps_milli(),
            decoder.duration_ms(),
        ) != (128, 96, 25_000, duration)
        {
            return Err("small HEVC metadata");
        }
        for (frame, expected) in reference.iter_mut().enumerate() {
            pixels.fill(0);
            let pts = decoder
                .next_frame(pixels)
                .map_err(|_| "small HEVC decode")?
                .ok_or("early small HEVC EOF")?;
            let actual = (pts, fingerprint(pixels));
            if source == Source::Streaming {
                if pts != frame as u64 * 40 {
                    return Err("small HEVC reference timestamp");
                }
                *expected = actual;
            } else if *expected != actual {
                println!(
                    "VIDEO small HEVC source={:?} frame={} pts={}",
                    source, frame, pts
                );
                return Err("small HEVC frame mismatch");
            }
        }
        if decoder.next_frame(pixels) != Ok(None) {
            return Err("small HEVC expected EOF");
        }
        drop(decoder);
        if (model.counts)() != u32::from(source != Source::Streaming) {
            return Err("small HEVC provider calls");
        }
    }
    println!("VIDEO small HEVC matched=25");
    Ok(())
}

fn run() -> Result<()> {
    let model = Model::load()?;
    let bytes = Arc::new(fs::read_to_vec(CLIP).map_err(|_| "read clip")?);
    let mut reference = [0; FRAMES];
    let mut pixels = vec![0; PIXELS];
    for source in [
        Source::File,
        Source::Bytes,
        Source::Prefix,
        Source::Streaming,
    ] {
        let last = if source == Source::Streaming { 0 } else { 7 };
        for mode in 0..=last {
            if let Err(why) = check(&model, source, mode, &bytes, &mut reference, &mut pixels) {
                println!("VIDEO source={:?} mode={}", source, mode);
                return Err(why);
            }
        }
    }
    small_hevc(&model, &mut pixels)?;
    long_gop(&model, &mut pixels)
}

fn main() {
    if let Err(why) = run() {
        println!("VIDEO fallback FAIL {}", why);
        process::exit(1);
    }
    println!("VIDEO fallback PASS");
}
