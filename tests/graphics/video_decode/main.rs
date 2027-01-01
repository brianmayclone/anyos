// SPDX-License-Identifier: MIT
#![no_std]
#![no_main]
use anyos_std::{format, fs, println, process, Vec};
anyos_std::entry!(main);
mod avc_chain;
mod queue;

use libvideo_gpu::{
    config::Config,
    packet::Packet,
    readback::{Error, FrameComparison, Layout},
    sequence::{AvcParameters, HevcOrder, HevcParameters, HevcStream, Sequence},
    vk::{self, Handle},
    Adapter, Profile,
};

// Check MP4 framing on the guest even if its only adapter runs on the CPU.
// These synthetic fragments exercise packaging, not picture decoding.
fn packet_test() -> bool {
    for profile in [Profile::AvcHigh, Profile::HevcMain, Profile::HevcMain10] {
        let (sample, expected, second): (&[u8], &[u8], u32) = match profile {
            Profile::AvcHigh => (
                &[0, 2, 0x65, 0x80, 0, 2, 0x65, 0x40, 0, 1, 10, 0, 1, 11],
                &[0, 0, 0, 1, 0x65, 0x80, 0, 0, 0, 1, 0x65, 0x40],
                6,
            ),
            _ => (
                &[
                    0, 3, 0x26, 1, 0x80, 0, 3, 0x26, 1, 0x40, 0, 2, 72, 1, 0, 2, 74, 1,
                ],
                &[0, 0, 0, 1, 0x26, 1, 0x80, 0, 0, 0, 1, 0x26, 1, 0x40],
                7,
            ),
        };
        let Ok(packet) = Packet::from_mp4(profile, sample, 2, 96) else {
            return false;
        };
        if !packet.end_of_sequence
            || !packet.end_of_stream
            || packet.bytes.len() != 96
            || packet.payload_len != expected.len()
            || !packet.bytes.starts_with(expected)
            || packet.offsets.as_slice() != [0, second]
            || packet.bytes[expected.len()..].iter().any(|b| *b != 0)
            || Packet::from_mp4(profile, &sample[..sample.len() - 1], 2, 96).is_ok()
        {
            return false;
        }
    }
    true
}

// Compare continuous decoding, a seek and an explicit EOS before the CRA.
// The host supplied presentation timestamps independently of the parser.
fn open_gop(name: &str, profile: Profile) -> Result<(), &'static str> {
    let record =
        fs::read_to_vec(&format!("/System/bin/{name}.cfg")).map_err(|_| "missing configuration")?;
    let data = fs::read_to_vec(&format!("/System/bin/{name}.gop")).map_err(|_| "missing GOP")?;
    let config = Config::hvcc(&record)?;
    if config.profile != profile || config.length_size != 4 {
        return Err("unexpected HEVC configuration");
    }
    let reference =
        fs::read_to_vec(&format!("/System/bin/{name}.order")).map_err(|_| "missing frame order")?;
    let first = data.get(2..6).ok_or("missing first sample length")?;
    let len = u32::from_le_bytes(first.try_into().unwrap()) as usize;
    let first = data[6..].get(..len).ok_or("missing first sample")?;
    let params = config.idr(first, 96)?.hevc_parameters()?;
    let reference_bytes = fs::read_to_vec(&format!("/System/bin/{name}.refs"))
        .map_err(|_| "missing HEVC reference sets")?;
    let mut refs = reference_bytes.as_slice();
    let mut slots = [None; 16];
    let mut model = queue::Model::default();
    let mut recorder = libvideo_gpu::HevcRecorder::new();
    let layout = Layout::new(&params.sequence())?;
    let planar = fs::read_to_vec(&format!("/System/bin/{name}.planar"))
        .map_err(|_| "missing planar clip")?;
    let planes = fs::read_to_vec(&format!("/System/bin/{name}.planes"))
        .map_err(|_| "missing two-plane clip")?;
    let mut comparison = FrameComparison::new(&layout, &reference, &planar)?;
    let (device, memory) = queue::comparison_device();
    // SAFETY: this device resolves only local mock staging and queue operations.
    let comparison_model = || unsafe {
        libvideo_gpu::HevcComparison::new(&device, &memory, &layout, &reference, &planar)
    };
    let mut staged = comparison_model()?;
    let mut coincident = comparison_model()?;
    let mut copies = planes.chunks_exact(layout.len());
    let mut samples = 0usize;
    let mut full_order = HevcOrder::new(&params);
    let mut seek_order = HevcOrder::new(&params);
    let mut eos_order = HevcOrder::new(&params);
    let mut full_tags = Vec::new();
    let mut seek_tags = Vec::new();
    let mut eos_tags = Vec::new();
    let mut cra = None;
    let mut tag = 0u64;
    let mut continuous = HevcStream::new(&config)?;
    let mut seek = HevcStream::new(&config)?;
    let mut boundary = HevcStream::new(&config)?;
    let mut input = data.as_slice();
    let mut suppressed = 0;
    while !input.is_empty() {
        let [kind, expected, a, b, c, d, rest @ ..] = input else {
            return Err("truncated GOP header");
        };
        let len = u32::from_le_bytes([*a, *b, *c, *d]) as usize;
        let (sample, tail) = rest.split_at_checked(len).ok_or("truncated GOP sample")?;
        let picture = continuous.push(sample, 96)?;
        if picture.nal_type != *kind || picture.suppress_rasl {
            return Err("unexpected continuous output restriction");
        }
        if *kind == 21 {
            seek.reset();
            seek_order.reset();
            seek_tags.clear();
            cra = Some(tag);
        }
        let after_seek = seek.push(sample, 96)?;
        let after_eos = if tail.first() == Some(&21) {
            let mut marked = sample.to_vec();
            marked.extend_from_slice(&[0, 0, 0, 2, 72, 1]);
            boundary.push(&marked, 96)?
        } else {
            boundary.push(sample, 96)?
        };
        if u8::from(after_seek.suppress_rasl) != *expected
            || after_eos.suppress_rasl != after_seek.suppress_rasl
            || after_eos.packet.bytes != picture.packet.bytes
        {
            return Err("random access differs from presentation order");
        }
        let plan = full_order.plan(&picture, tag, |t| full_tags.push(t))?;
        let [a, b, c, d, count, rest @ ..] = refs else {
            return Err("missing HEVC reference record");
        };
        if plan.poc != i32::from_le_bytes([*a, *b, *c, *d]) {
            return Err("HEVC picture order count mismatch");
        }
        let (expected_refs, remaining) = rest
            .split_at_checked(usize::from(*count) * 4)
            .ok_or("truncated HEVC reference record")?;
        refs = remaining;
        let feedback = tag as u32 + 1;
        let dxva = plan.dxva_picture(&params, feedback)?;
        let flags = match *kind {
            19 | 20 => 7,
            21 => 5,
            _ => 0,
        };
        if dxva[30] != flags
            || dxva[20..22] != plan.set_bits.to_le_bytes()
            || i32::from_le_bytes(dxva[120..124].try_into().unwrap()) != plan.poc
            || dxva[228..232] != feedback.to_le_bytes()
            || dxva[216..224] != [0xff; 8]
        {
            return Err("HEVC DXVA current picture mismatch");
        }
        // This sentinel view never enters a driver call. Exercise the same
        // typed slot construction on the guest as in the host pointer tests.
        let extent = vk::Extent2D {
            width: params.sequence().coded_width,
            height: params.sequence().coded_height,
        };
        let layers = u32::from(params.dpb().max_dec_pic_buffering_minus1[0]) + 1;
        let valid = plan.with_slots(
            vk::ImageView::from_raw(1),
            extent,
            layers,
            |setup, active| {
                i32::from(dxva[6]) == setup.slot_index
                    && active.len() == usize::from(*count)
                    && active.iter().all(|s| s.slot_index != setup.slot_index)
                    && plan.setup.is_none_or(|s| i32::from(s) == setup.slot_index)
                    && active.iter().map(|s| s.slot_index).eq(plan
                        .before
                        .into_iter()
                        .chain(plan.after)
                        .filter(|&s| s != 0xff)
                        .map(i32::from))
            },
        )?;
        if !valid {
            return Err("HEVC Vulkan slot model mismatch");
        }
        let mut targets = expected_refs.chunks_exact(4);
        // DXVA short-term sets index RefPicList, not the DPB directly.
        // Match each entry to its active layer and the host's signed POC.
        let mut used = [false; 15];
        let sets = plan.before.into_iter().chain(plan.after);
        for (slot, &index) in sets.zip(&dxva[200..216]) {
            if slot == 0xff {
                if index != 0xff {
                    return Err("extra HEVC DXVA reference index");
                }
                continue;
            }
            let index = usize::from(index);
            if index >= used.len() || used[index] || dxva[124 + index] != slot {
                return Err("invalid HEVC DXVA reference index");
            }
            used[index] = true;
            let offset = 140 + 4 * index;
            let poc = i32::from_le_bytes(dxva[offset..offset + 4].try_into().unwrap());
            let bytes = targets.next().ok_or("extra HEVC reference")?;
            let target = i32::from_le_bytes(bytes.try_into().unwrap());
            if poc != target
                || Some(slot) == plan.setup
                || plan.reference_poc(slot) != Some(target)
                || slots.get(usize::from(slot)) != Some(&Some(target))
            {
                return Err("HEVC reference slot mismatch");
            }
        }
        // A picture can stay in RefPicList without being used by this
        // slice. Carry only the listed layers forward so that a later
        // reference cannot silently recover a previously dropped picture.
        let mut retained = [None; 16];
        for (&slot, bytes) in dxva[124..139].iter().zip(dxva[140..200].chunks_exact(4)) {
            if slot == 0xff {
                continue;
            }
            let poc = i32::from_le_bytes(bytes.try_into().unwrap());
            let layer = usize::from(slot);
            if slot == dxva[6]
                || slots.get(layer) != Some(&Some(poc))
                || retained[layer].replace(poc).is_some()
            {
                return Err("invalid retained HEVC DXVA surface");
            }
        }
        slots = retained;
        if targets.next().is_some() {
            return Err("missing active HEVC reference");
        }
        if let Some(slot) = plan.setup {
            *slots
                .get_mut(usize::from(slot))
                .ok_or("invalid HEVC setup slot")? = Some(plan.poc);
        }
        let buffer = vk::Buffer::from_raw(3);
        let output = vk::ImageView::from_raw(2);
        let dpb = vk::ImageView::from_raw(1);
        let session = vk::VideoSessionKHR::from_raw(4);
        let parameters = vk::VideoSessionParametersKHR::from_raw(5);
        let resources = libvideo_gpu::HevcResources {
            query: vk::QueryPool::from_raw(6),
            session,
            parameters,
            input: buffer,
            output_view: output,
            dpb_view: dpb,
            layers,
            dpb: vk::Image::from_raw(7),
            output: vk::Image::from_raw(8),
            staging: vk::Buffer::from_raw(9),
        };
        recorder.with_frame(
            &resources,
            &plan,
            &layout,
            |first, images, input, begin, info| {
                let previous = if tag == 0 {
                    vk::ImageLayout::UNDEFINED
                } else {
                    vk::ImageLayout::VIDEO_DECODE_DPB_KHR
                };
                let valid = first == (tag == 0)
                    && images[0].old_layout == previous
                    && images[0].subresource_range.layer_count == layers
                    && input.size == picture.packet.bytes.len() as u64
                    && begin.video_session == session
                    && begin.video_session_parameters == parameters
                    && begin.reference_slot_count == u32::from(*count) + 1
                    && !begin.p_reference_slots.is_null()
                    && info.src_buffer_range == picture.packet.bytes.len() as u64
                    && info.dst_picture_resource.coded_extent == extent
                    && info.reference_slot_count == u32::from(*count)
                    && !info.p_setup_reference_slot.is_null()
                    && !info.p_next.is_null();
                if !valid {
                    return Err("HEVC Vulkan serial model mismatch");
                }
                Ok(())
            },
        )?;
        let copy = copies.next().ok_or("missing two-plane frame")?;
        let shared = libvideo_gpu::HevcResources {
            output: resources.dpb,
            output_view: resources.dpb_view,
            ..resources
        };
        // SAFETY: both comparisons use comparison_device() above and own
        // independent staging allocations and recording histories.
        unsafe {
            queue::compare_frame(&mut staged, &resources, &plan, copy, tag)?;
            queue::compare_frame(&mut coincident, &shared, &plan, copy, tag)?;
        }
        model.check(&resources, &plan, &layout, || {
            samples += comparison.compare(copy)?;
            Ok(())
        })?;
        let seek_plan = seek_order.plan(&after_seek, tag, |t| seek_tags.push(t))?;
        let described = seek_plan.with_coding_scope(
            session,
            parameters,
            buffer,
            output,
            dpb,
            layers,
            |_, _| (),
        );
        if seek_plan.dxva_picture(&params, feedback).is_ok() == after_seek.suppress_rasl {
            return Err("HEVC DXVA unexpected picture after seek");
        }
        if described.is_ok() == after_seek.suppress_rasl {
            return Err("HEVC unexpected decode after seek");
        }
        eos_order.push(&after_eos, tag, |t| eos_tags.push(t))?;
        tag += 1;
        suppressed += usize::from(after_seek.suppress_rasl);
        input = tail;
    }
    println!(
        "VIDEO queue model {} consumed={} timeout=stopped decoded=0",
        name, model.consumed
    );
    if copies.next().is_some() || !copies.remainder().is_empty() {
        return Err("unused two-plane clip data");
    }
    println!(
        "VIDEO comparison model {} frames={} samples={} decoded=0",
        name,
        comparison.finish()?,
        samples
    );
    println!(
        "VIDEO staging model {} frames={} decoded=0",
        name,
        staged.finish()?
    );
    println!(
        "VIDEO coincident model {} frames={} decoded=0",
        name,
        coincident.finish()?
    );
    if !refs.is_empty() {
        return Err("unused HEVC reference records");
    }
    println!(
        "VIDEO references {} pictures={} matched decoded=0",
        name, tag
    );
    println!("VIDEO slot model {} pictures={} decoded=0", name, tag);
    println!(
        "VIDEO command model {} pictures={} skipped={} scope=checked serial=checked decoded=0",
        name, tag, suppressed
    );
    full_order.finish(|t| full_tags.push(t));
    seek_order.finish(|t| seek_tags.push(t));
    eos_order.finish(|t| eos_tags.push(t));
    let cra = cra.ok_or("missing CRA")?;
    let order = reference.iter().copied().map(u64::from);
    let suffix = order.clone().skip_while(|&t| t != cra);
    let joined = order.clone().filter(|&t| t < cra).chain(suffix.clone());
    if !full_tags.iter().copied().eq(order)
        || !seek_tags.iter().copied().eq(suffix)
        || !eos_tags.iter().copied().eq(joined)
    {
        return Err("HEVC order differs from ffprobe");
    }
    println!(
        "VIDEO order {} continuous={} seek={} eos={} decoded=0",
        name,
        full_tags.len(),
        seek_tags.len(),
        eos_tags.len()
    );
    if suppressed == 0 {
        return Err("missing HEVC leading pictures");
    }
    println!("VIDEO DXVA HEVC {} refs=matched decoded=0", name);
    println!(
        "VIDEO GOP {} continuous=0 seek={} eos={} decoded=0",
        name, suppressed, suppressed
    );
    Ok(())
}

// Keep WPP fixtures out of the list used for Vulkan session probes.
fn wpp_sample(name: &str, profile: Profile) -> Result<(), &'static str> {
    let record =
        fs::read_to_vec(&format!("/System/bin/{name}.cfg")).map_err(|_| "missing configuration")?;
    let sample =
        fs::read_to_vec(&format!("/System/bin/{name}.nal")).map_err(|_| "missing sample")?;
    let config = Config::hvcc(&record)?;
    let idr = config.idr(&sample, 96)?;
    let seq = idr.sequence;
    if config.profile != profile
        || (seq.coded_width, seq.coded_height) != (320, 256)
        || idr.packet.offsets.as_slice() != [0]
    {
        return Err("unexpected WPP profile, dimensions or slice count");
    }
    let triple = idr.hevc_parameters()?;
    if !triple.with_records(|_, sps, pps| {
        pps.flags.entropy_coding_sync_enabled_flag() == 1
            && pps.flags.tiles_enabled_flag() == 0
            && sps.log2_min_luma_coding_block_size_minus3
                + sps.log2_diff_max_min_luma_coding_block_size
                == 3
    }) {
        return Err("expected WPP with 64-pixel coding tree units");
    }
    idr.hevc_picture(&triple)?;
    println!("VIDEO WPP {} 320x256 slices=1 parsed decoded=0", name);
    Ok(())
}

// ffprobe demuxes these samples on the host. Exercise configuration and
// packet preparation together, without feeding any bytes to a decoder.
fn sample(
    name: &str,
    expected: Profile,
    avc: &mut Option<AvcParameters>,
    hevc: &mut Vec<HevcParameters>,
) -> Result<Sequence, &'static str> {
    let record =
        fs::read_to_vec(&format!("/System/bin/{name}.cfg")).map_err(|_| "missing configuration")?;
    let sample =
        fs::read_to_vec(&format!("/System/bin/{name}.nal")).map_err(|_| "missing sample")?;
    let mut config = match expected {
        Profile::AvcHigh => Config::avcc(&record)?,
        _ => Config::hvcc(&record)?,
    };
    if config.profile != expected
        || config.length_size != 4
        || config.sps.is_empty()
        || config.pps.is_empty()
        || config.vps.is_empty() != (expected == Profile::AvcHigh)
    {
        return Err("wrong profile or parameter sets");
    }
    let idr = config.idr(&sample, 96)?;
    let seq = idr.sequence;
    compare_fixture(name, &seq)?;
    if expected == Profile::AvcHigh {
        let pair = idr.avc_parameters()?;
        idr.avc_picture(&pair)?;
        let vui = pair.vui().ok_or("missing sample VUI")?;
        pair.with_records(|sps, pps| {
            println!(
                "VIDEO AVC SPS level={} refs={} frame={} poc={} right={} bottom={} tick={} scale={} reorder={} buffer={}",
                sps.level_idc, sps.max_num_ref_frames, sps.log2_max_frame_num_minus4,
                sps.pic_order_cnt_type, sps.frame_crop_right_offset, sps.frame_crop_bottom_offset,
                vui.num_units_in_tick, vui.time_scale, vui.max_num_reorder_frames, vui.max_dec_frame_buffering
            );
            println!(
                "VIDEO PPS avc cabac={} transform8={} qp={} chroma={} second={}",
                pps.flags.entropy_coding_mode_flag(),
                pps.flags.transform_8x8_mode_flag(),
                pps.pic_init_qp_minus26,
                pps.chroma_qp_index_offset,
                pps.second_chroma_qp_index_offset
            );
        });
        *avc = Some(pair);
    } else {
        let triple = idr.hevc_parameters()?;
        idr.hevc_picture(&triple)?;
        let vui = triple.vui().ok_or("missing HEVC sample VUI")?;
        triple.with_records(|_, sps, pps| {
            println!(
                "VIDEO HEVC {} profile={} depth={} buffer={} reorder={} poc={} min={} diff={} tick={} scale={} qp={} weighted={}",
                name, triple.tier().general_profile_idc, sps.bit_depth_luma_minus8,
                triple.dpb().max_dec_pic_buffering_minus1[0], triple.dpb().max_num_reorder_pics[0],
                sps.log2_max_pic_order_cnt_lsb_minus4, sps.log2_min_luma_coding_block_size_minus3,
                sps.log2_diff_max_min_luma_coding_block_size, vui.vui_num_units_in_tick,
                vui.vui_time_scale, pps.init_qp_minus26, pps.flags.weighted_pred_flag()
            );
        });
        hevc.push(triple);
    }
    println!(
        "VIDEO IDR {} pps={} sps={} vps={:?}",
        name, idr.pps_id, seq.id, idr.vps_id
    );
    // A real IDR sample must never silently use an unrelated or absent PPS.
    let available = core::mem::take(&mut config.pps);
    if config.idr(&sample, 96).is_ok() {
        return Err("accepted missing PPS");
    }
    config.pps = available;
    println!(
        "VIDEO SPS {} id={} coded={}x{} left={} top={}",
        name, seq.id, seq.coded_width, seq.coded_height, seq.left, seq.top
    );
    println!(
        "VIDEO SPS {} visible={}x{} depth={}",
        name, seq.width, seq.height, seq.bit_depth
    );
    let reference = fs::read_to_vec(&format!("/System/bin/{name}.idr"))
        .map_err(|_| "missing reference slices")?;
    let packet = idr.packet;
    if packet.bytes.get(..packet.payload_len) != Some(reference.as_slice()) {
        return Err("IDR bytes differ from host reference");
    }
    if packet.offsets.first() != Some(&0)
        || packet.bytes.len() % 96 != 0
        || packet.payload_len < 6
        || packet.bytes[packet.payload_len..].iter().any(|&b| b != 0)
    {
        return Err("invalid range");
    }
    for &offset in &packet.offsets {
        let start = offset as usize;
        let nal = packet.bytes.get(start..start + 5).ok_or("short slice")?;
        if nal[..4] != [0, 0, 0, 1]
            || !match expected {
                Profile::AvcHigh => nal[4] & 31 == 5,
                _ => matches!(nal[4] >> 1, 19 | 20),
            }
        {
            return Err("expected IDR slice");
        }
    }
    println!(
        "VIDEO MP4 {} vps={} sps={} pps={} slices={} payload={} range={}",
        name,
        config.vps.len(),
        config.sps.len(),
        config.pps.len(),
        packet.offsets.len(),
        packet.payload_len,
        packet.bytes.len()
    );
    Ok(seq)
}

// This tests the comparator, never the driver. Corrupt each component in
// isolation, then restore it before trying the next one.
fn compare_fixture(name: &str, seq: &Sequence) -> Result<(), &'static str> {
    let reference = fs::read_to_vec(&format!("/System/bin/{name}.yuv"))
        .map_err(|_| "missing planar reference")?;
    let mut planes = fs::read_to_vec(&format!("/System/bin/{name}.planes"))
        .map_err(|_| "missing plane fixture")?;
    let layout = Layout::new(seq)?;
    let count = layout
        .compare(&planes, &reference)
        .map_err(|_| "fixture mismatch")?;
    let bytes = if seq.bit_depth == 10 { 2 } else { 1 };
    let pitch = seq.coded_width as usize * bytes;
    let y = seq.top as usize * pitch + seq.left as usize * bytes;
    let u = layout.regions(0)[1].buffer_offset as usize
        + seq.top as usize / 2 * pitch
        + seq.left as usize * bytes;
    let mask = if bytes == 2 { 64 } else { 1 };
    for (plane, offset) in [('Y', y), ('U', u), ('V', u + bytes)] {
        planes[offset] ^= mask;
        let result = layout.compare(&planes, &reference);
        planes[offset] ^= mask;
        if !matches!(result,Err(Error::Mismatch{plane:p,x:0,y:0,..}) if p==plane) {
            return Err("missed corrupt component");
        }
    }
    println!(
        "VIDEO comparison {} source=fixture samples={} corrupt=Y,U,V rejected decoded=0",
        name, count
    );
    Ok(())
}

fn frame_count(name: &str) -> usize {
    match name {
        "avcp" => 19,
        "og8" | "og10" => 13,
        _ => 1,
    }
}

// Separate entry point. Never feed .planes to the hardware verification path.
fn verify(name: &str, profile: Profile, target: &str) -> Result<libvideo_gpu::Proof, &'static str> {
    let (vendor, device) = target.split_once(':').ok_or("expected vendor:device")?;
    let vendor = u32::from_str_radix(vendor, 16).map_err(|_| "invalid vendor")?;
    let device = u32::from_str_radix(device, 16).map_err(|_| "invalid device")?;
    let load = |ext: &str| fs::read_to_vec(&format!("/System/bin/{name}.{ext}"));
    let cfg = load("cfg").map_err(|_| "missing configuration")?;
    let frames = frame_count(name);
    if frames > 1 {
        let expected = frames * 128 * 96 * 3 / 2;
        let data = load("gop").map_err(|_| "missing GOP")?;
        let planar = load("planar").map_err(|_| "missing planar clip")?;
        let bytes = if profile == Profile::HevcMain10 { 2 } else { 1 };
        if planar.len() != expected * bytes {
            return Err("wrong planar reference length");
        }
        let mut input = data.as_slice();
        let mut samples = Vec::with_capacity(frames);
        for _ in 0..frames {
            // HEVC fixtures prefix the length with NAL type and seek suppression.
            if name != "avcp" {
                input = input.get(2..).ok_or("truncated GOP annotations")?;
            }
            let [a, b, c, d, rest @ ..] = input else {
                return Err("truncated GOP header");
            };
            let len = u32::from_le_bytes([*a, *b, *c, *d]) as usize;
            let (sample, tail) = rest.split_at_checked(len).ok_or("truncated GOP sample")?;
            if sample.is_empty() {
                return Err("empty GOP sample");
            }
            samples.push(sample);
            input = tail;
        }
        if !input.is_empty() {
            return Err("trailing GOP data");
        }
        // SAFETY: explicit isolated hardware probe with generated inputs.
        // Only the planar reference is available to the comparison path.
        let proof = if name == "avcp" {
            unsafe {
                libvideo_gpu::verify_native_avc_clip(vendor, device, &cfg, &samples, &planar)?
            }
        } else {
            let order = load("order").map_err(|_| "missing frame order")?;
            if order.len() != frames {
                return Err("wrong HEVC frame order length");
            }
            unsafe {
                libvideo_gpu::verify_native_hevc_clip(
                    profile, vendor, device, &cfg, &samples, &order, &planar,
                )?
            }
        };
        if proof.samples != expected || (proof.vendor, proof.device) != (vendor, device) {
            return Err("incomplete or mismatched clip proof");
        }
        return Ok(proof);
    }
    let nal = load("nal").map_err(|_| "missing IDR")?;
    let reference = load("yuv").map_err(|_| "missing planar reference")?;
    // SAFETY: this isolated test uses only generated fixtures injected
    // in the private overlay. The process exits on every result.
    unsafe { libvideo_gpu::verify_native_idr(profile, vendor, device, &cfg, &nal, &reference) }
}

fn main() {
    let mut sequences = Vec::new();
    let mut avc = None;
    let mut hevc = Vec::new();
    let mut args = [0; process::ARGS_MAX];
    let command = process::args(&mut args).trim();
    if let Some(request) = command.strip_prefix("--verify-") {
        let Some((name, target)) = request.split_once(' ') else {
            process::exit(1)
        };
        let profile = match name {
            "avc" | "avcp" => Profile::AvcHigh,
            "hevc" | "og8" => Profile::HevcMain,
            "main10" | "og10" => Profile::HevcMain10,
            _ => process::exit(1),
        };
        match verify(name, profile, target) {
            Ok(p) => {
                println!(
                    "PROOF {} card \"{}\" {:04x}:{:04x}",
                    name, p.name, p.vendor, p.device
                );
                let frames = frame_count(name);
                println!("PROOF {} matched={} decoded={}", name, p.samples, frames);
                println!("PROOF {} PASS", name);
            }
            Err(reason) => {
                println!("PROOF {} error={} decoded=0", name, reason);
                println!("PROOF {} FAIL", name);
                process::exit(1);
            }
        }
        return;
    }
    if command == "--samples" {
        if let Err(reason) = avc_chain::check() {
            println!("VIDEO AVC chain failed {}", reason);
            process::exit(1);
        }
        for (name, profile) in [
            ("avc", Profile::AvcHigh),
            ("hevc", Profile::HevcMain),
            ("main10", Profile::HevcMain10),
        ] {
            match sample(name, profile, &mut avc, &mut hevc) {
                Ok(seq) => sequences.push(seq),
                Err(reason) => {
                    println!("VIDEO MP4 {} failed {}", name, reason);
                    process::exit(1);
                }
            }
        }
        for (name, profile) in [("wpp8", Profile::HevcMain), ("wpp10", Profile::HevcMain10)] {
            if let Err(reason) = wpp_sample(name, profile) {
                println!("VIDEO WPP {} failed {}", name, reason);
                process::exit(1);
            }
        }
        for (name, profile) in [("og8", Profile::HevcMain), ("og10", Profile::HevcMain10)] {
            if let Err(reason) = open_gop(name, profile) {
                println!("VIDEO GOP {} failed {}", name, reason);
                process::exit(1);
            }
        }
        println!("VIDEO MP4 samples passed profiles=3 linked=3 missing-pps=rejected");
    }
    if !packet_test() {
        println!("VIDEO packet test failed");
        anyos_std::process::exit(1);
    }
    println!("VIDEO packet test passed profiles=3 slices=2 aligned=96 end-markers=2");
    let mut created = false;
    let mut report = |card: Adapter, profile: Profile, result: Result<u32, &'static str>| {
        let (width, height) = sequences
            .iter()
            .find(|s| s.profile == profile)
            .map(|s| (s.coded_width, s.coded_height))
            .unwrap_or((1920, 1088));
        println!(
            "VIDEO {:04x}:{:04x} Vulkan {}.{}.{} {:?} {}x{}",
            card.vendor,
            card.device,
            (card.api >> 22) & 127,
            (card.api >> 12) & 1023,
            card.api & 4095,
            profile,
            width,
            height
        );
        match result {
            Ok(queue) => {
                created = true;
                println!(
                    "VIDEO session=created memory=ready parameters={} images=ready upload=ready queue={} decoded=0",
                    match (avc.is_some(), profile) {
                        (false, _) => "empty",
                        (true, Profile::AvcHigh) => "avc-sps-pps",
                        (true, _) => "hevc-vps-sps-pps",
                    }, queue
                );
            }
            Err(reason) => println!("VIDEO skipped {}", reason),
        }
    };
    let result = if let Some(pair) = &avc {
        libvideo_gpu::probe_avc(pair, &mut report).and_then(|_| {
            hevc.iter()
                .try_for_each(|triple| libvideo_gpu::probe_hevc(triple, &mut report))
        })
    } else {
        libvideo_gpu::probe(report)
    };
    if let Err(reason) = result {
        println!("VIDEO unavailable {}", reason);
    }
    if !created {
        println!("VIDEO session=none");
    }
    println!("VIDEO inventory complete");
}
