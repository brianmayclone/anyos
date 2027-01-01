// SPDX-License-Identifier: MIT
//! Feed the Rust buffers into the same Win64 transport used by voutput.exe.
//! Keep the synthetic transport check separate from explicit D3D11 submission.
use crate::{print, Clip, Config, DxvaPacket, Input, Profile, Result, CLIPS};
use alloc::{format, vec::Vec};
use core::marker::PhantomData;
use core::sync::atomic::{AtomicBool, Ordering};

pub(super) mod hevc;

static IN_USE: AtomicBool = AtomicBool::new(false);

#[repr(C)]
struct Payload<'a> {
    kind: u32,
    data: *const u8,
    size: u32,
    borrow: PhantomData<&'a [u8]>,
}

const _: () = assert!(core::mem::size_of::<Payload>() == 24);

unsafe extern "C" {
    fn anyos_d3d11_test(
        profile: u32,
        vendor: u32,
        device: u32,
        input: *const Payload,
        count: u32,
        reference: *const u8,
        size: u32,
    ) -> i32;
    fn anyos_dxva_submit_model(actual: *const Payload, expected: *const Payload, count: u32)
        -> i32;
}

fn buffers<const N: usize>(parts: [(u32, &[u8]); N]) -> Result<[Payload<'_>; N]> {
    if parts.iter().any(|(_, b)| b.is_empty() || b.len() > 65536) {
        return Err("DXVA fixture exceeds model buffer limits");
    }
    Ok(parts.map(|(kind, bytes)| Payload {
        kind,
        data: bytes.as_ptr(),
        size: bytes.len() as u32,
        borrow: PhantomData,
    }))
}

/// Each tuple contains the D3D11 buffer type, the parser output and the
/// independently packed reference. Only AVC requires the matrix here.
pub(super) fn check<const N: usize>(parts: [(u32, &[u8], &[u8]); N]) -> Result<()> {
    let actual = buffers(parts.map(|(kind, bytes, _)| (kind, bytes)))?;
    let expected = buffers(parts.map(|(kind, _, bytes)| (kind, bytes)))?;
    // The C model has one scratch buffer shared by all profiles.
    if IN_USE.swap(true, Ordering::Acquire) {
        return Err("DXVA model in use");
    }
    // SAFETY: Both arrays contain N Win64 Payload records. All slices remain
    // readable for the synchronous check. The model retains no pointers.
    let result = unsafe { anyos_dxva_submit_model(actual.as_ptr(), expected.as_ptr(), N as u32) };
    IN_USE.store(false, Ordering::Release);
    if result != 1 {
        return Err("DXVA submission or final buffer cleanup mismatch");
    }
    Ok(())
}

const AVC_SAMPLES: usize = 126 * 94 * 3 / 2;

pub(super) fn test(clip: &Clip, adapter: Option<(u32, u32)>) -> Result<()> {
    let Input::Idr {
        tight,
        bytes,
        controls,
    } = clip.kind
    else {
        return Err("invalid fixture");
    };
    let (profile, config) = match clip.profile {
        Profile::AvcHigh => (0, Config::avcc(clip.config)?),
        Profile::HevcMain => (1, Config::hvcc(clip.config)?),
        Profile::HevcMain10 => (2, Config::hvcc(clip.config)?),
    };
    if config.profile != clip.profile || config.length_size != 4 {
        return Err("unexpected IDR configuration");
    }
    let idr = config.idr(clip.input, 1)?;
    let seq = &idr.sequence;
    let depth = if profile == 2 { 10 } else { 8 };
    let (coded, visible, samples) = if profile == 0 {
        ((128, 96), (126, 94), AVC_SAMPLES)
    } else {
        ((320, 192), (320, 192), hevc::FRAME_SAMPLES)
    };
    if (seq.coded_width, seq.coded_height) != coded
        || (seq.left, seq.top) != (0, 0)
        || (seq.width, seq.height) != visible
        || seq.bit_depth != depth
        || tight.len() != samples * if depth == 10 { 2 } else { 1 }
    {
        return Err("unexpected D3D11 output layout");
    }

    let packet = DxvaPacket::from_mp4(clip.profile, clip.input, config.length_size)?;
    if packet.bytes.as_slice() != bytes || packet.controls.as_slice() != controls {
        return Err("unexpected DXVA packets");
    }
    if profile != 0
        && libvideo_gpu::readback::Layout::new(seq)?.compare(tight, clip.planar) != Ok(samples)
    {
        return Err("HEVC IDR reference mismatch");
    }
    let Some((vendor, device)) = adapter else {
        let picture = idr.dxva_hevc_picture(0, 1)?;
        let expected = match clip.profile {
            Profile::HevcMain => fixture!("still8", ".picture"),
            Profile::HevcMain10 => fixture!("still10", ".picture"),
            _ => return Err("unexpected model profile"),
        };
        return check([
            (0, &picture, expected),
            (5, &packet.controls, controls),
            (6, &packet.bytes, bytes),
        ]);
    };
    let submit = |parts: &[Payload<'_>]| {
        // SAFETY: all payloads and the tightly packed NV12/P010 reference
        // remain readable until the synchronous decoder and comparison return.
        unsafe {
            anyos_d3d11_test(
                profile,
                vendor,
                device,
                parts.as_ptr(),
                parts.len() as u32,
                tight.as_ptr(),
                tight.len() as u32,
            )
        }
    };
    let matched = if clip.profile == Profile::AvcHigh {
        let picture = idr.dxva_avc_picture(0, 1)?;
        submit(&buffers([
            (0, &picture.parameters),
            (4, &picture.matrix),
            (5, &packet.controls),
            (6, &packet.bytes),
        ])?)
    } else {
        let picture = idr.dxva_hevc_picture(0, 1)?;
        submit(&buffers([
            (0, &picture),
            (5, &packet.controls),
            (6, &packet.bytes),
        ])?)
    };
    if matched != 1 {
        return Err("decoder or picture comparison failed");
    }
    Ok(())
}

const CHAIN_FRAMES: usize = 19;
const CHAIN_SAMPLES: usize = CHAIN_FRAMES * 128 * 96 * 3 / 2;

fn avc_frames(
    config: &Config<'_>,
    samples: &[&[u8]; CHAIN_FRAMES],
    replay: bool,
    model: bool,
) -> Result<Vec<libvideo_gpu::sequence::DxvaAvcFrame>> {
    use libvideo_gpu::sequence::DxvaAvcChain;
    let mut frames = Vec::new();
    frames
        .try_reserve_exact(if replay {
            2 * CHAIN_FRAMES
        } else {
            CHAIN_FRAMES
        })
        .map_err(|_| "AVC frame allocation failed")?;
    let (mut chain, first) = DxvaAvcChain::start(config, samples[0])?;
    frames.push(first);
    for pass in 0..=usize::from(replay) {
        if pass != 0 {
            frames.push(chain.restart(config, samples[0])?);
        }
        for (i, sample) in samples.iter().enumerate().skip(1) {
            if model
                && i == 15
                && !matches!(chain.push(samples[16]), Err("unexpected AVC frame number"))
            {
                return Err("DXVA AVC gap not rejected");
            }
            if replay && i + 1 == CHAIN_FRAMES {
                // Both markers must terminate the parser without entering the DXVA data.
                let mut last = Vec::new();
                last.try_reserve_exact(sample.len() + 10)
                    .map_err(|_| "AVC tail allocation failed")?;
                last.extend_from_slice(sample);
                last.extend_from_slice(&[0, 0, 0, 1, 10, 0, 0, 0, 1, 11]);
                let frame = chain.push(&last)?;
                if !frame.packet.end_of_sequence
                    || !frame.packet.end_of_stream
                    || !matches!(chain.push(samples[1]), Err("AVC sequence has ended"))
                {
                    return Err("AVC end markers not enforced");
                }
                frames.push(frame);
            } else {
                frames.push(chain.push(sample)?);
            }
        }
    }
    Ok(frames)
}

fn test_chain(clip: &Clip, reference: &[u8], vendor: u32, device: u32, replay: bool) -> Result<()> {
    let config = Config::avcc(clip.config)?;
    if config.profile != Profile::AvcHigh
        || config.length_size != 4
        || reference.len() != CHAIN_SAMPLES
    {
        return Err("unexpected AVC chain configuration");
    }
    let samples = clip.samples::<CHAIN_FRAMES>(0)?;
    if samples.iter().any(|sample| sample.len() > 65536) {
        return Err("oversized AVC chain sample");
    }
    let seq = config.idr(samples[0], 1)?.sequence;
    if (seq.coded_width, seq.coded_height) != (128, 96)
        || (seq.left, seq.top, seq.width, seq.height) != (0, 0, 128, 96)
        || seq.bit_depth != 8
    {
        return Err("unexpected AVC chain dimensions");
    }

    // Finish building the owning vector before borrowing any picture or
    // matrix bytes. Each frame keeps its own slice controls and bitstream.
    let frames = avc_frames(&config, &samples, replay, false)?;
    let mut repeated = Vec::new();
    let reference = if replay {
        repeated
            .try_reserve_exact(2 * CHAIN_SAMPLES)
            .map_err(|_| "AVC replay reference allocation failed")?;
        repeated.extend_from_slice(reference);
        repeated.extend_from_slice(reference);
        repeated.as_slice()
    } else {
        reference
    };
    let mut payloads = Vec::new();
    payloads
        .try_reserve_exact(frames.len() * 4)
        .map_err(|_| "AVC payload allocation failed")?;
    for frame in &frames {
        payloads.extend(buffers([
            (0, &frame.picture.parameters),
            (4, &frame.picture.matrix),
            (5, &frame.packet.controls),
            (6, &frame.packet.bytes),
        ])?);
    }
    // SAFETY: all groups of four descriptors and their backing frames
    // stay live for the synchronous comparison with packed NV12 pictures.
    let matched = unsafe {
        anyos_d3d11_test(
            0,
            vendor,
            device,
            payloads.as_ptr(),
            payloads.len() as u32,
            reference.as_ptr(),
            reference.len() as u32,
        )
    };
    if matched != 1 {
        return Err("AVC chain decode or comparison failed");
    }
    Ok(())
}

/// One explicit D3D11 test per diagnostic process. The model path never
/// invokes this entry point.
#[no_mangle]
pub extern "C" fn anyos_d3d11_idr(selector: u32, vendor: u32, device: u32, seek: u32) -> i32 {
    let selected = selector
        .checked_sub(1)
        .and_then(|i| crate::CARD.get(i as usize))
        .and_then(|card| {
            let inputs = if card.profile == Profile::AvcHigh {
                &CLIPS[..]
            } else {
                &crate::D3D11_HEVC[..]
            };
            inputs.iter().find(|c| c.name == card.name)
        });
    let Some(clip) = selected.filter(|c| {
        seek == 0
            || (seek <= 2 && matches!(c.kind, Input::Hevc(..)))
            || (seek == 2 && matches!(c.kind, Input::AvcChain(_)))
    }) else {
        print("D3D11 invalid fixture\nD3D11 FAIL decoded=0\n");
        return 1;
    };
    let result = match clip.kind {
        Input::Hevc(order, planes) => hevc::run(clip, order, planes, seek, Some((vendor, device))),
        Input::AvcChain(reference) => test_chain(clip, reference, vendor, device, seek == 2),
        Input::Idr { .. } => test(clip, Some((vendor, device))),
        Input::DxvaAvc | Input::CardIdr | Input::CardGop(..) => Err("Vulkan fixture"),
    };
    if let Err(reason) = result {
        print(&format!("D3D11 error={}\nD3D11 FAIL decoded=0\n", reason));
        return 1;
    }
    if matches!(clip.kind, Input::Hevc(..)) {
        let (suffix, frames) = match seek {
            1 => ("-seek", hevc::TAIL),
            2 => ("-replay", hevc::FRAMES + hevc::TAIL),
            _ => ("", hevc::FRAMES),
        };
        print(&format!(
            "D3D11 PROOF {}{} {:04x}:{:04x} frames={} matched={} decoded=1\n",
            clip.name,
            suffix,
            vendor,
            device,
            frames,
            frames * hevc::FRAME_SAMPLES
        ));
    } else if matches!(clip.kind, Input::AvcChain(_)) {
        let (suffix, passes) = if seek == 2 { ("-replay", 2) } else { ("", 1) };
        print(&format!(
            "D3D11 PROOF {}{} {:04x}:{:04x} frames={} matched={} decoded=1\n",
            clip.name,
            suffix,
            vendor,
            device,
            CHAIN_FRAMES * passes,
            CHAIN_SAMPLES * passes
        ));
    } else {
        print(&format!(
            "D3D11 PROOF {} {:04x}:{:04x} matched={} decoded=1\n",
            clip.name,
            vendor,
            device,
            if clip.profile == Profile::AvcHigh {
                AVC_SAMPLES
            } else {
                hevc::FRAME_SAMPLES
            }
        ));
    }
    0
}

/// Check every transferred byte and retry the original picture after a gap.
pub(super) fn check_chain(
    record: &[u8],
    samples: &[&[u8]; 19],
    mut reference: &[u8],
) -> Result<()> {
    let config = Config::avcc(record)?;
    for frame in avc_frames(&config, samples, true, true)? {
        let (header, rest) = reference
            .split_at_checked(1048)
            .ok_or("short DXVA frame header")?;
        let (picture, lengths) = header.split_at(1040);
        let packet = &frame.packet;
        if lengths[..4] != (packet.controls.len() as u32).to_le_bytes()
            || lengths[4..] != (packet.bytes.len() as u32).to_le_bytes()
        {
            return Err("DXVA AVC buffer lengths differ");
        }
        let (controls, rest) = rest
            .split_at_checked(packet.controls.len())
            .ok_or("short DXVA slice controls")?;
        let (bytes, tail) = rest
            .split_at_checked(packet.bytes.len())
            .ok_or("short DXVA bitstream")?;
        check([
            (0, &frame.picture.parameters, picture),
            (4, &frame.picture.matrix, &[16; 224]),
            (5, &packet.controls, controls),
            (6, &packet.bytes, bytes),
        ])?;
        reference = tail;
    }
    if !reference.is_empty() {
        return Err("extra DXVA frame data");
    }
    Ok(())
}
