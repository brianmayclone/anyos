// SPDX-License-Identifier: MIT
//! Compare the HEVC plan for the actual card fixtures with FFmpeg trace_headers.
mod command;
use super::{Clip, Config, Result};
use libvideo_gpu::sequence::{HevcOrder, HevcStream};

pub(super) fn check(clip: &Clip, trace: &[u8]) -> Result<()> {
    compare(clip, trace)?;
    // The opening IDR has no references. The second picture uses that IDR.
    // Change the bit count and the first reference POC independently.
    let mut wrong = trace.to_vec();
    if wrong.len() < 20 || wrong[3] != 0 || wrong[11] == 0 {
        return Err("missing initial HEVC prediction");
    }
    for offset in [8, 16] {
        wrong[offset] ^= 1;
        if compare(clip, &wrong).is_ok() {
            return Err("accepted altered HEVC reference set");
        }
        wrong[offset] ^= 1;
    }
    Ok(())
}

fn compare(clip: &Clip, mut trace: &[u8]) -> Result<()> {
    let samples = clip.samples::<13>(2)?;
    let config = Config::hvcc(clip.config)?;
    let params = config.idr(samples[0], 1)?.hevc_parameters()?;
    let mut stream = HevcStream::new(&config)?;
    let mut planner = HevcOrder::new(&params);
    // Track the last reference written to each reconstruction layer independently
    // of the planner's POC lookup. Non-reference writes invalidate old contents.
    let mut layers = [None; 16];
    for (i, sample) in samples.iter().enumerate() {
        let unit = stream.push(sample, 1)?;
        let plan = planner.plan(&unit, i as u64, |_| {})?;
        let [lo, hi, nal, count, a, b, c, d, rest @ ..] = trace else {
            return Err("short HEVC trace header");
        };
        let poc = i32::from_le_bytes([*a, *b, *c, *d]);
        if plan.set_bits != u16::from_le_bytes([*lo, *hi])
            || *nal != unit.nal_type
            || poc != plan.poc
        {
            return Err("HEVC slice disagrees with FFmpeg reference set");
        }
        let (active, remaining) = rest
            .split_at_checked(usize::from(*count) * 4)
            .ok_or("short HEVC trace references")?;
        trace = remaining;
        let mut expected = active.chunks_exact(4);
        let target = plan
            .reconstruction_slot()
            .ok_or("missing HEVC reconstruction")?;
        for (slots, before) in [(&plan.before, true), (&plan.after, false)] {
            for &slot in slots.iter().filter(|&&s| s != 0xff) {
                let bytes = expected.next().ok_or("extra HEVC reference")?;
                let prior = i32::from_le_bytes(bytes.try_into().unwrap());
                if (before && prior >= poc)
                    || (!before && prior <= poc)
                    || slot == target
                    || plan.reference_poc(slot) != Some(prior)
                    || layers.get(usize::from(slot)) != Some(&Some(prior))
                {
                    return Err("HEVC reference layer disagrees with FFmpeg");
                }
            }
        }
        let retain = *nal >= 16 || *nal & 1 != 0;
        if expected.next().is_some() || plan.setup != retain.then_some(target) {
            return Err("HEVC missing reference or wrong setup");
        }
        let capacity = u32::from(params.dpb().max_dec_pic_buffering_minus1[0]) + 1;
        command::check(&plan, *nal, capacity, active)?;
        *layers
            .get_mut(usize::from(target))
            .ok_or("invalid HEVC layer")? = retain.then_some(poc);
    }
    if !trace.is_empty() {
        return Err("extra HEVC trace data");
    }
    Ok(())
}
