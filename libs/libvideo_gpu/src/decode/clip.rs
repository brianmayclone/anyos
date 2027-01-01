// SPDX-License-Identifier: MIT
//! Explicit HEVC clip diagnostic. Reuse a single session and input allocation.
use super::{serial::HevcResources, Config, Frame, HevcComparison, Layout, Profile, Proof, Result};
use crate::{
    input::Input,
    readback::FrameComparison,
    sequence::{HevcOrder, HevcParameters, HevcStream},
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
        Some((samples, order)),
    )
}

pub(crate) struct Clip<'a> {
    config: &'a Config<'a>,
    parameters: &'a HevcParameters,
    samples: &'a [&'a [u8]],
    pub(crate) order: &'a [u8],
    largest: u64,
}

impl<'a> Clip<'a> {
    // Preflight every sample before opening a device. Reparse for actual
    // alignment during upload instead of retaining a second clip in memory.
    pub(super) fn prepare(
        config: &'a Config<'a>,
        parameters: &'a HevcParameters,
        samples: &'a [&'a [u8]],
        order: &'a [u8],
        layout: &Layout,
        reference: &[u8],
    ) -> Result<Self> {
        FrameComparison::new(layout, order, reference)?;
        let mut stream = HevcStream::new(config)?;
        let mut planner = HevcOrder::new(parameters);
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
        })
    }

    pub(crate) fn capacity(&self, alignment: u64) -> Result<u64> {
        if !(1..=crate::packet::MAX_ALIGNMENT).contains(&alignment) {
            return Err("invalid HEVC clip alignment");
        }
        let size = self.largest.next_multiple_of(alignment);
        if size > crate::packet::MAX_BYTES as u64 {
            return Err("HEVC clip packet too large");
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
        resources: HevcResources,
    ) -> Result<()> {
        let mut stream = HevcStream::new(self.config)?;
        let mut planner = HevcOrder::new(self.parameters);
        let mut comparison =
            HevcComparison::new(device, memory, &frame.layout, self.order, frame.reference)?;
        // One initial-state buffer per picture, all released with the pool.
        let commands = device
            .allocate_command_buffers(
                &vk::CommandBufferAllocateInfo::default()
                    .command_pool(pool)
                    .level(vk::CommandBufferLevel::PRIMARY)
                    .command_buffer_count(self.samples.len() as u32),
            )
            .map_err(|_| "HEVC clip command allocation failed")?;
        for (index, sample) in self.samples.iter().enumerate() {
            let unit = stream.push(sample, alignment)?;
            let plan = planner.plan(&unit, index as u64, |_| {})?;
            input.write(&unit.packet)?;
            let result = comparison.execute(instance, queue, commands[index], &resources, &plan);
            // Propagate before returning any error: owners include the input,
            // session, DPB, pool, device and instance in the outer IDR path.
            frame.pending.set(comparison.pending());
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
    let clip = Clip::prepare(&config, &parameters, &samples, &[0, 1], &layout, &planar).unwrap();
    assert_eq!(clip.capacity(1), Ok(10));
    assert_eq!(clip.capacity(9), Ok(18));
    assert!(clip.capacity(0).is_err());
    assert!(clip.capacity(4097).is_err());
    assert!(Clip::prepare(&config, &parameters, &samples, &[1, 0], &layout, &planar).is_err());
    let broken = [samples[0], &samples[1][..5]];
    assert!(Clip::prepare(&config, &parameters, &broken, &[0, 1], &layout, &planar).is_err());
}
