// SPDX-License-Identifier: MIT
//! HEVC open GOP diagnostics. The model and hardware use the same picture
//! preparation. Only the explicit hardware path may open a D3D11 adapter.
use super::{anyos_d3d11_test, buffers, check, Clip, Config, DxvaPacket, Profile, Result, Vec};
use libvideo_gpu::{
    readback::{FrameComparison, Layout},
    sequence::{HevcOrder, HevcStream},
};

pub(super) const FRAMES: usize = 13;
pub(super) const SAMPLES: usize = FRAMES * 128 * 96 * 3 / 2;

pub(crate) fn run(
    clip: &Clip,
    order: &[u8],
    planes: &[u8],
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
    if (seq.coded_width, seq.coded_height) != (128, 96)
        || (seq.left, seq.top, seq.width, seq.height) != (0, 0, 128, 96)
        || seq.bit_depth != depth
        || planes.len() != FRAMES * layout.len()
    {
        return Err("unexpected HEVC array layout");
    }

    // FFmpeg produced planar pictures in display order and interleaved
    // pictures in decode order. Validate the mapping before any driver call.
    let mut comparison = FrameComparison::new(&layout, order, clip.planar)?;
    let mut stream = HevcStream::new(&config)?;
    let mut planner = HevcOrder::new(&params);
    let mut display = Vec::new();
    display
        .try_reserve_exact(FRAMES)
        .map_err(|_| "HEVC order allocation")?;
    let mut frames = Vec::new();
    frames
        .try_reserve_exact(FRAMES)
        .map_err(|_| "HEVC frame allocation")?;
    for (i, (sample, reference)) in samples
        .iter()
        .zip(planes.chunks_exact(layout.len()))
        .enumerate()
    {
        let unit = stream.push(sample, 1)?;
        let plan = planner.plan(&unit, i as u64, |tag| display.push(tag as u8))?;
        let picture = plan.dxva_picture(&params, i as u32 + 1)?;
        let packet = DxvaPacket::from_mp4(clip.profile, sample, config.length_size)?;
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
        comparison.compare(reference)?;
        frames.push((picture, packet));
    }
    planner.finish(|tag| display.push(tag as u8));
    if display != order || comparison.finish()? != FRAMES {
        return Err("unexpected HEVC display order");
    }
    let Some((vendor, device)) = adapter else {
        return Ok(());
    };
    let mut payloads = Vec::new();
    payloads
        .try_reserve_exact(FRAMES * 3)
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
