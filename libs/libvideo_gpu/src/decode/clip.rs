// SPDX-License-Identifier: MIT
//! Explicit AVC and HEVC clip diagnostic. Reuse a single session and input allocation.
use super::{
    serial::VideoResources, AvcComparison, Config, Frame, HevcComparison, Layout, Parameters,
    Profile, Proof, Result, VideoLimits,
};
use crate::{
    input::Input,
    readback::FrameComparison,
    sequence::{AvcChain, AvcFrame, HevcOrder, HevcStream},
};
use ash::vk;

#[cfg(target_os = "none")]
/// # Safety
/// Same trusted fixture and lifetime requirements as [verify_hevc_clip].
pub unsafe fn verify_native_hevc_clip(
    profile: Profile,
    vendor: u32,
    device: u32,
    record: &[u8],
    samples: &[&[u8]],
    order: &[u8],
    reference: &[u8],
) -> Result<Proof> {
    verify_hevc_clip(
        &crate::loader()?,
        profile,
        vendor,
        device,
        record,
        samples,
        order,
        reference,
    )
}

/// Compare one complete HEVC sequence on a uniquely selected hardware adapter.
/// # Safety
/// Only use trusted generated single-slice samples matching the hvcC. The
/// payload is not fully validated. Run in an isolated diagnostic and exit
/// after this call. Keep the loader alive, especially on uncertain completion.
pub unsafe fn verify_hevc_clip(
    entry: &ash::Entry,
    profile: Profile,
    vendor: u32,
    device: u32,
    record: &[u8],
    samples: &[&[u8]],
    order: &[u8],
    reference: &[u8],
) -> Result<Proof> {
    verify_hevc_clip_with_limits(
        entry,
        profile,
        vendor,
        device,
        record,
        samples,
        order,
        reference,
        |_| {},
    )
}

/// Like [verify_hevc_clip], reporting the selected profile's limits before
/// checking the clip's coded extent and reference requirements.
///
/// # Safety
/// The same fixture and process lifetime requirements as [verify_hevc_clip] apply.
pub unsafe fn verify_hevc_clip_with_limits(
    entry: &ash::Entry,
    profile: Profile,
    vendor: u32,
    device: u32,
    record: &[u8],
    samples: &[&[u8]],
    order: &[u8],
    reference: &[u8],
    report: fn(VideoLimits),
) -> Result<Proof> {
    verify_hevc_clip_traced(
        entry,
        profile,
        vendor,
        device,
        record,
        samples,
        order,
        reference,
        report,
        |_, _, _, _, _| {},
    )
}

pub(super) type Trace = fn(usize, u8, &crate::sequence::HevcReferences, i32, Option<i32>);

/// Report each completed query in decode order (one-based frame number,
/// NAL type, reference plan, VkResult, optional raw decode status).
/// # Safety
/// The same requirements as [verify_hevc_clip] apply.
pub unsafe fn verify_hevc_clip_traced(
    entry: &ash::Entry,
    profile: Profile,
    vendor: u32,
    device: u32,
    record: &[u8],
    samples: &[&[u8]],
    order: &[u8],
    reference: &[u8],
    report: fn(VideoLimits),
    trace: Trace,
) -> Result<Proof> {
    if profile == Profile::AvcHigh
        || !(2..=256).contains(&samples.len())
        || samples.len() != order.len()
    {
        return Err("invalid HEVC clip profile or count");
    }
    super::verify(
        entry,
        profile,
        vendor,
        device,
        record,
        samples[0],
        reference,
        Some((samples, order, trace)),
        report,
    )
}

#[cfg(target_os = "none")]
/// # Safety
/// Same trusted fixture and lifetime requirements as [verify_avc_clip].
pub unsafe fn verify_native_avc_clip(
    vendor: u32,
    device: u32,
    record: &[u8],
    samples: &[&[u8]],
    reference: &[u8],
) -> Result<Proof> {
    verify_avc_clip(
        &crate::loader()?,
        vendor,
        device,
        record,
        samples,
        reference,
    )
}

/// Compare one progressive AVC IDR followed by consecutive reference P pictures.
/// # Safety
/// Use only trusted generated slices matching the avcC. Keep the loader
/// alive and exit the isolated diagnostic after this call, even on failure.
pub unsafe fn verify_avc_clip(
    entry: &ash::Entry,
    vendor: u32,
    device: u32,
    record: &[u8],
    samples: &[&[u8]],
    reference: &[u8],
) -> Result<Proof> {
    if !(2..=256).contains(&samples.len()) {
        return Err("invalid AVC clip count");
    }
    // The accepted AVC subset has no leading or reordered pictures.
    let order: [u8; 256] = core::array::from_fn(|i| i as u8);
    super::verify(
        entry,
        Profile::AvcHigh,
        vendor,
        device,
        record,
        samples[0],
        reference,
        Some((samples, &order[..samples.len()], |_, _, _, _, _| {})),
        |_| {},
    )
}

// Use exactly the same parser for preflight and the device-aligned upload.
// At most one packet is retained by the walker at a time.
fn walk_avc(
    config: &Config<'_>,
    samples: &[&[u8]],
    alignment: u64,
    mut visit: impl FnMut(usize, &AvcFrame) -> Result<()>,
) -> Result<()> {
    let (first, rest) = samples.split_first().ok_or("missing AVC IDR")?;
    let (mut chain, idr) = AvcChain::start(config, first, alignment)?;
    if idr.packet.offsets.as_slice() != [0] {
        return Err("expected one AVC IDR slice");
    }
    visit(0, &idr)?;
    drop(idr);
    for (i, sample) in rest.iter().enumerate() {
        visit(i + 1, &chain.push(sample, alignment)?)?;
    }
    Ok(())
}

pub(crate) struct Clip<'a> {
    config: &'a Config<'a>,
    parameters: Parameters<'a>,
    samples: &'a [&'a [u8]],
    pub(crate) order: &'a [u8],
    largest: u64,
    pub(super) trace: Trace,
}

impl<'a> Clip<'a> {
    // Preflight every sample before opening a device. Reparse for actual
    // alignment during upload instead of retaining a second clip in memory.
    pub(super) fn prepare(
        config: &'a Config<'a>,
        parameters: Parameters<'a>,
        samples: &'a [&'a [u8]],
        order: &'a [u8],
        layout: &Layout,
        reference: &[u8],
    ) -> Result<Self> {
        FrameComparison::new(layout, order, reference)?;
        let Parameters::Hevc(triple) = parameters else {
            let mut largest = 0;
            walk_avc(config, samples, 1, |index, plan| {
                if order.get(index).copied().map(usize::from) != Some(index) {
                    return Err("AVC presentation order mismatch");
                }
                largest = largest.max(plan.packet.bytes.len() as u64);
                Ok(())
            })?;
            return Ok(Self {
                config,
                parameters,
                samples,
                order,
                largest,
                trace: |_, _, _, _, _| {},
            });
        };
        let mut stream = HevcStream::new(config)?;
        let mut planner = HevcOrder::new(triple);
        let mut largest = 0;
        let mut remaining = order.iter().copied();
        let mut valid = true;
        let mut emit = |tag| {
            if remaining.next().map(u64::from) != Some(tag) {
                valid = false;
            }
        };
        for (i, sample) in samples.iter().enumerate() {
            let unit = stream.push(sample, 1)?;
            if unit.suppress_rasl {
                return Err("suppressed HEVC clip picture");
            }
            largest = largest.max(unit.packet.bytes.len() as u64);
            planner.plan(&unit, i as u64, &mut emit)?;
        }
        planner.finish(emit);
        if !valid || remaining.next().is_some() {
            return Err("HEVC presentation order mismatch");
        }
        Ok(Self {
            config,
            parameters,
            samples,
            order,
            largest,
            trace: |_, _, _, _, _| {},
        })
    }

    pub(crate) fn capacity(&self, alignment: u64) -> Result<u64> {
        if !(1..=crate::packet::MAX_ALIGNMENT).contains(&alignment) {
            return Err("invalid video clip alignment");
        }
        let size = self.largest.next_multiple_of(alignment);
        if size > crate::packet::MAX_BYTES as u64 {
            return Err("video clip packet too large");
        }
        Ok(size)
    }

    pub(super) unsafe fn execute(
        &self,
        frame: &Frame<'_>,
        instance: &ash::Instance,
        device: &ash::Device,
        memory: &vk::PhysicalDeviceMemoryProperties,
        queue: vk::Queue,
        pool: vk::CommandPool,
        input: &Input<'_>,
        alignment: u64,
        resources: VideoResources,
    ) -> Result<()> {
        let super::Target::Compare(reference) = frame.target else {
            return Err("clip requires a reference");
        };
        // One initial-state buffer per picture, all released with the pool.
        let commands = device
            .allocate_command_buffers(
                &vk::CommandBufferAllocateInfo::default()
                    .command_pool(pool)
                    .level(vk::CommandBufferLevel::PRIMARY)
                    .command_buffer_count(self.samples.len() as u32),
            )
            .map_err(|_| "clip command allocation failed")?;
        let Parameters::Hevc(triple) = self.parameters else {
            let mut comparison =
                AvcComparison::new(device, memory, &frame.layout, self.order, reference)?;
            walk_avc(self.config, self.samples, alignment, |index, plan| {
                input.write(&plan.packet)?;
                let result = comparison.execute(instance, queue, commands[index], &resources, plan);
                // The caller must retain all resources if the fence is unresolved.
                frame.pending.set(comparison.pending());
                result
            })?;
            if comparison.finish()? != self.samples.len() {
                return Err("incomplete AVC clip");
            }
            return Ok(());
        };
        let mut stream = HevcStream::new(self.config)?;
        let mut planner = HevcOrder::new(triple);
        let mut comparison =
            HevcComparison::new(device, memory, &frame.layout, self.order, reference)?;
        for (index, sample) in self.samples.iter().enumerate() {
            let unit = stream.push(sample, alignment)?;
            let plan = planner.plan(&unit, index as u64, |_| {})?;
            input.write(&unit.packet)?;
            let result = comparison.execute(instance, queue, commands[index], &resources, &plan);
            // Propagate before returning any error: owners include the input,
            // session, DPB, pool, device and instance in the outer IDR path.
            frame.pending.set(comparison.pending());
            if let Some((code, status)) = comparison.take_query() {
                (self.trace)(index + 1, unit.nal_type, &plan, code, status);
            }
            result?;
        }
        if comparison.finish()? != self.samples.len() {
            return Err("incomplete HEVC clip");
        }
        Ok(())
    }
}

#[test]
fn clip_preflight_checks_order_and_largest_aligned_packet_before_device_creation() {
    use alloc::vec;
    let profile = Profile::HevcMain;
    let parameters = crate::sequence::tests::hevc_parameters(profile);
    let config = Config {
        profile,
        length_size: 1,
        vps: vec![],
        sps: vec![],
        pps: vec![],
    };
    let seq = parameters.sequence();
    let layout = Layout::new(&seq).unwrap();
    // Two IDR headers with PPS 9 and slice type I. No device sees the payload.
    let samples: [&[u8]; 2] = [&[4, 40, 1, 0x85, 0x30], &[6, 40, 1, 0x85, 0x30, 1, 2]];
    let planar = vec![0; seq.width as usize * seq.height as usize * 3];
    let clip = Clip::prepare(
        &config,
        Parameters::Hevc(&parameters),
        &samples,
        &[0, 1],
        &layout,
        &planar,
    )
    .unwrap();
    assert_eq!(clip.capacity(1), Ok(10));
    assert_eq!(clip.capacity(9), Ok(18));
    assert!(clip.capacity(0).is_err());
    assert!(clip.capacity(4097).is_err());
    assert!(Clip::prepare(
        &config,
        Parameters::Hevc(&parameters),
        &samples,
        &[1, 0],
        &layout,
        &planar
    )
    .is_err());
    let broken = [samples[0], &samples[1][..5]];
    assert!(Clip::prepare(
        &config,
        Parameters::Hevc(&parameters),
        &broken,
        &[0, 1],
        &layout,
        &planar
    )
    .is_err());
}
