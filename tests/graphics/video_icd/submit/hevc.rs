// SPDX-License-Identifier: MIT
//! HEVC open GOP diagnostics. The model and hardware use the same picture
//! preparation. Only the explicit hardware path may open a D3D11 adapter.
use super::{anyos_d3d11_test, buffers, check, Clip, Config, DxvaPacket, Profile, Result, Vec};
use libvideo_gpu::{
    readback::{FrameComparison, Layout},
    sequence::{HevcOrder, HevcStream},
};

pub(super) const FRAMES: usize = 13;
pub(super) const TAIL: usize = 5;
pub(super) const FRAME_SAMPLES: usize = 320 * 192 * 3 / 2;

pub(crate) fn run(
    clip: &Clip,
    order: &[u8],
    planes: &[u8],
    mode: u32,
    adapter: Option<(u32, u32)>,
) -> Result<()> {
    let (profile, depth) = match clip.profile {
        Profile::HevcMain => (1, 8),
        Profile::HevcMain10 => (2, 10),
        _ => return Err("unexpected HEVC profile"),
    };
    let config = Config::hvcc(clip.config)?;
    let samples = clip.samples::<FRAMES>(2)?;
    if config.profile != clip.profile
        || config.length_size != 4
        || order.len() != FRAMES
        || samples.iter().any(|s| s.len() > 65536)
    {
        return Err("invalid HEVC clip");
    }
    let params = config.idr(samples[0], 1)?.hevc_parameters()?;
    let seq = params.sequence();
    let layout = Layout::new(&seq)?;
    let extent = (seq.coded_width, seq.coded_height);
    if !(extent == (320, 192) || (adapter.is_none() && extent == (128, 96)))
        || (seq.left, seq.top) != (0, 0)
        || (seq.width, seq.height) != extent
        || seq.bit_depth != depth
        || planes.len() != FRAMES * layout.len()
    {
        return Err("unexpected HEVC array layout");
    }

    // FFmpeg produced planar pictures in display order and interleaved
    // pictures in decode order. Validate the mapping before any driver call.
    let mut comparison = FrameComparison::new(&layout, order, clip.planar)?;
    for frame in planes.chunks_exact(layout.len()) {
        comparison.compare(frame)?;
    }
    comparison.finish()?;

    let passes: &[bool] = match mode {
        0 => &[false],
        1 => &[true],
        2 => &[false, true],
        _ => return Err("invalid HEVC diagnostic mode"),
    };
    let mut selected = Vec::new();
    if mode != 0 {
        selected
            .try_reserve_exact((FRAMES + TAIL) * layout.len())
            .map_err(|_| "HEVC seek references")?;
    }
    let mut stream = HevcStream::new(&config)?;
    let mut planner = HevcOrder::new(&params);
    let mut display = Vec::new();
    display
        .try_reserve_exact(FRAMES)
        .map_err(|_| "HEVC order allocation")?;
    let mut frames = Vec::new();
    frames
        .try_reserve_exact(FRAMES + TAIL)
        .map_err(|_| "HEVC frame allocation")?;

    let mut previous = [None; 16];
    let mut mapping = [None; 16];
    for &seek in passes {
        let base = frames.len();
        if seek {
            stream.reset();
            planner.reset();
            display.clear();
        }
        // ffprobe locates the CRA at the start of the final five display
        // positions. Decode from that packet with an empty DPB and discard
        // leading RASLs. Keep original packet tags for the order check.
        let expected = if seek { &order[FRAMES - TAIL..] } else { order };
        let start = usize::from(expected[0]);
        if start != (if seek { FRAMES - TAIL - 3 } else { 0 }) {
            return Err("invalid HEVC entry point");
        }
        for (i, (sample, reference)) in samples
            .iter()
            .zip(planes.chunks_exact(layout.len()))
            .enumerate()
            .skip(start)
        {
            let mut final_sample = Vec::new();
            let last = seek && i + 1 == FRAMES;
            let sample = if last {
                // Append length-prefixed EOS and EOB, neither belongs in DXVA.
                final_sample
                    .try_reserve_exact(sample.len() + 12)
                    .map_err(|_| "HEVC tail allocation")?;
                final_sample.extend_from_slice(sample);
                final_sample.extend_from_slice(&[0, 0, 0, 2, 72, 1, 0, 0, 0, 2, 74, 1]);
                final_sample.as_slice()
            } else {
                *sample
            };
            let unit = stream.push(sample, 1)?;
            if (seek && i == start && unit.nal_type != 21)
                || unit.suppress_rasl == expected.contains(&(i as u8))
            {
                return Err("HEVC random access disagrees with display order");
            }
            let plan = planner.plan(&unit, i as u64, |tag| display.push(tag as u8))?;
            if unit.suppress_rasl {
                if plan.dxva_picture(&params, 1).is_ok() {
                    return Err("unexpected RASL job");
                }
                continue;
            }
            let mut picture = plan.dxva_picture(&params, frames.len() as u32 + 1)?;
            if mode == 2 {
                // Keep the same array across the jump, but do not let an old
                // copy of the expected picture pass a missing-write check.
                let layer = usize::from(picture[6]);
                if !seek {
                    previous[layer] = Some(reference);
                } else {
                    let count = usize::from(picture[7]) + 1;
                    for entry in &mut picture[124..139] {
                        if *entry != 0xff {
                            *entry = mapping[*entry as usize].ok_or("missing replay layer")?;
                        }
                    }
                    let target = (0..count)
                        .find(|&index| {
                            !picture[124..139].contains(&(index as u8))
                                && previous[index] != Some(reference)
                        })
                        .ok_or("no fresh HEVC replay surface")?;
                    mapping[layer] = Some(target as u8);
                    picture[6] = target as u8;
                    previous[target] = Some(reference);
                }
            }
            let packet = DxvaPacket::from_mp4(clip.profile, sample, config.length_size)?;
            if last && !(packet.end_of_sequence && packet.end_of_stream) {
                return Err("missing HEVC end markers");
            }
            if adapter.is_none() {
                // Derive the short-slice transfer from the independently framed
                // four-byte Annex B packet. This fixture has one slice per AU.
                let mut data = unit.packet.bytes[1..unit.packet.payload_len].to_vec();
                data.resize(data.len() + 128 - data.len() % 128, 0);
                let mut controls = [0; 10];
                controls[4..8].copy_from_slice(&(data.len() as u32).to_le_bytes());
                // The native probe checks the packed reference table against
                // FFmpeg. Here verify its transport and independently check the
                // current POC against the fixture's consecutive display numbers.
                let mut expected = picture;
                expected[228..232].copy_from_slice(&(frames.len() as u32 + 1).to_le_bytes());
                let position = order
                    .iter()
                    .position(|&tag| tag as usize == i)
                    .ok_or("missing HEVC display position")?;
                expected[120..124].copy_from_slice(&(position as i32).to_le_bytes());
                check([
                    (0, &picture, &expected),
                    (5, &packet.controls, &controls),
                    (6, &packet.bytes, &data),
                ])?;
            }
            if mode != 0 {
                selected.extend_from_slice(reference);
            }
            frames.push((picture, packet));
        }
        if seek {
            // EOS must have drained the planner without an explicit finish.
            if !matches!(
                stream.push(samples[start], 1),
                Err("HEVC stream already ended")
            ) {
                return Err("HEVC stream continued past EOB");
            }
        } else {
            planner.finish(|tag| display.push(tag as u8));
        }
        if display != expected || frames.len() - base != expected.len() {
            return Err("unexpected HEVC display order");
        }
    }
    let Some((vendor, device)) = adapter else {
        return Ok(());
    };
    let planes = if mode != 0 {
        selected.as_slice()
    } else {
        planes
    };
    let mut payloads = Vec::new();
    payloads
        .try_reserve_exact(frames.len() * 3)
        .map_err(|_| "HEVC payload allocation")?;
    for (picture, packet) in &frames {
        payloads.extend(buffers([
            (0, picture),
            (5, &packet.controls),
            (6, &packet.bytes),
        ])?);
    }
    // SAFETY: all triples borrow the completed frame vector. Its storage and
    // the packed reference planes remain live for the synchronous C call.
    let matched = unsafe {
        anyos_d3d11_test(
            profile,
            vendor,
            device,
            payloads.as_ptr(),
            payloads.len() as u32,
            planes.as_ptr(),
            planes.len() as u32,
        )
    };
    if matched != 1 {
        return Err("HEVC sequence decode or comparison failed");
    }
    Ok(())
}
