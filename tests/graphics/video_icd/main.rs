// SPDX-License-Identifier: MIT
//! Isolated WXE diagnostic. No driver is opened without explicit arguments.
#![no_std]
extern crate alloc;
use alloc::format;
use libvideo_gpu::config::Config;
use libvideo_gpu::packet::{DxvaPacket, Packet};
use libvideo_gpu::{
    verify_avc_clip, verify_dxva_avc, verify_hevc_clip_traced, verify_idr_with_limits, Profile,
    Proof, VideoLimits,
};
use windows::print;
mod model;
mod submit;
mod windows;

type Result<T> = core::result::Result<T, &'static str>;

// The Win64 compiler calls this before extending large stack frames. Touch
// every guard page without changing RAX (the requested allocation size).
core::arch::global_asm!(
    ".globl __chkstk",
    "__chkstk:",
    "lea r11, [rsp + 8]",
    "mov r10, rax",
    "2:",
    "cmp r10, 4096",
    "jb 3f",
    "sub r11, 4096",
    "test byte ptr [r11], 0",
    "sub r10, 4096",
    "jmp 2b",
    "3:",
    "sub r11, r10",
    "test byte ptr [r11], 0",
    "ret",
);

#[no_mangle]
static _fltused: i32 = 0;

#[derive(Clone, Copy)]
enum Input {
    Idr {
        bytes: &'static [u8],
        controls: &'static [u8],
        tight: &'static [u8],
    },
    Hevc(&'static [u8], &'static [u8]),
    AvcChain(&'static [u8]),
    DxvaAvc,
    CardIdr,
    CardGop(&'static [u8], usize, usize),
}

#[derive(Clone, Copy)]
struct Clip {
    name: &'static str,
    profile: Profile,
    config: &'static [u8],
    input: &'static [u8],
    kind: Input,
    planar: &'static [u8],
}

macro_rules! fixture {
    ($name:literal, $suffix:literal) => {
        include_bytes!(concat!(env!("VIDEO_FIXTURES"), "/", $name, $suffix))
    };
}
macro_rules! clip {
    ($name:literal, $profile:expr, $input:literal, $reference:literal, $kind:expr) => {
        Clip {
            name: $name,
            profile: $profile,
            config: fixture!($name, ".cfg"),
            input: fixture!($name, $input),
            kind: $kind,
            planar: fixture!($name, $reference),
        }
    };
    ($name:literal, $profile:expr, idr) => {
        clip!(
            $name,
            $profile,
            ".nal",
            ".yuv",
            Input::Idr {
                bytes: fixture!($name, ".dxva"),
                controls: fixture!($name, ".short"),
                tight: fixture!($name, ".tight"),
            }
        )
    };
    ($name:literal, $profile:expr, gop) => {
        clip!(
            $name,
            $profile,
            ".gop",
            ".planar",
            Input::Hevc(fixture!($name, ".order"), fixture!($name, ".planes"))
        )
    };
}
const CLIPS: [Clip; 6] = [
    clip!("og8", Profile::HevcMain, gop),
    clip!("og10", Profile::HevcMain10, gop),
    clip!("avc", Profile::AvcHigh, idr),
    clip!("hevc", Profile::HevcMain, idr),
    clip!("main10", Profile::HevcMain10, idr),
    clip!(
        "avcp",
        Profile::AvcHigh,
        ".gop",
        ".planar",
        Input::AvcChain(fixture!("avcp", ".planes"))
    ),
];

// Keep the small crop and DXVA fixtures for the COM model. The Vulkan
// diagnostic uses larger HEVC inputs under the same command-line names.
const CARD: [Clip; 8] = [
    Clip {
        name: "og8",
        ..clip!(
            "large8",
            Profile::HevcMain,
            ".gop",
            ".planar",
            Input::CardGop(fixture!("large8", ".order"), 320, 192)
        )
    },
    Clip {
        name: "og10",
        ..clip!(
            "large10",
            Profile::HevcMain10,
            ".gop",
            ".planar",
            Input::CardGop(fixture!("large10", ".order"), 320, 192)
        )
    },
    CLIPS[2],
    Clip {
        name: "hevc",
        ..clip!("still8", Profile::HevcMain, ".nal", ".yuv", Input::CardIdr)
    },
    Clip {
        name: "main10",
        ..clip!(
            "still10",
            Profile::HevcMain10,
            ".nal",
            ".yuv",
            Input::CardIdr
        )
    },
    CLIPS[5],
    clip!(
        "hd8",
        Profile::HevcMain,
        ".gop",
        ".planar",
        Input::CardGop(fixture!("hd8", ".order"), 1920, 1080)
    ),
    Clip {
        name: "dxva-avc",
        profile: Profile::AvcHigh,
        config: &[],
        input: fixture!("avc", ".dxva"),
        kind: Input::DxvaAvc,
        planar: fixture!("avc", ".yuv"),
    },
];

fn picture_status(
    frame: usize,
    nal: u8,
    plan: &libvideo_gpu::sequence::HevcReferences,
    result: i32,
    status: Option<i32>,
) {
    let refs = |slots: &[u8]| {
        let mut list = alloc::string::String::new();
        for &slot in slots.iter().take_while(|&&s| s != 0xff) {
            if !list.is_empty() {
                list.push(',');
            }
            if let Some(poc) = plan.reference_poc(slot) {
                list.push_str(&format!("{slot}:{poc}"));
            }
        }
        list
    };
    let slot = |s: Option<u8>| s.map_or(-1, i32::from);
    let status = status.map_or_else(|| format!("unavailable"), |value| format!("{value}"));
    print(&format!(
        "ICD HEVC frame={frame} nal={nal} poc={} set_bits={} before=[{}] after=[{}] setup={} reconstruction={} vk_result={result} status={status}\n",
        plan.poc, plan.set_bits, refs(&plan.before), refs(&plan.after), slot(plan.setup), slot(plan.reconstruction_slot())
    ));
}

fn limits(l: VideoLimits) {
    print(&format!(
        "ICD requested={}x{} slots={} active={} minCodedExtent={}x{} maxCodedExtent={}x{} maxDpbSlots={} maxActiveReferencePictures={}\n",
        l.requested.width, l.requested.height, l.slots, l.active,
        l.min.width, l.min.height, l.max.width, l.max.height, l.max_dpb_slots, l.max_active
    ));
}

/// Return a one-based selector before the service opens a driver.
/// # Safety
/// The service passes the readable first token of its command line.
#[no_mangle]
pub unsafe extern "C" fn anyos_video_select(name: *const u8, len: usize) -> u32 {
    let token = unsafe { core::slice::from_raw_parts(name, len) };
    CARD.iter()
        .position(|c| c.name.as_bytes() == token)
        .map_or(0, |i| i as u32 + 1)
}

impl Clip {
    fn samples<const N: usize>(&self, metadata: usize) -> Result<[&[u8]; N]> {
        let mut data = self.input;
        let mut samples: [&[u8]; N] = [&[]; N];
        for sample in &mut samples {
            let [a, b, c, d, rest @ ..] = data.get(metadata..).ok_or("short metadata")? else {
                return Err("truncated clip");
            };
            let len = u32::from_le_bytes([*a, *b, *c, *d]) as usize;
            if len == 0 {
                return Err("empty sample");
            }
            (*sample, data) = rest.split_at_checked(len).ok_or("short sample")?;
        }
        if !data.is_empty() {
            return Err("extra clip bytes");
        }
        Ok(samples)
    }

    unsafe fn verify(&self, entry: &ash::Entry, vendor: u32, device: u32) -> Result<Proof> {
        match self.kind {
            Input::DxvaAvc => verify_dxva_avc(
                entry,
                vendor,
                device,
                fixture!("avc", ".picture"),
                &[16; 224],
                self.input,
                fixture!("avc", ".short"),
                u32::from(fixture!("avc", ".level")[0]),
                126,
                94,
                self.planar,
                limits,
            ),
            Input::Idr { .. } | Input::CardIdr => verify_idr_with_limits(
                entry,
                self.profile,
                vendor,
                device,
                self.config,
                self.input,
                self.planar,
                limits,
            ),
            // Only the HEVC fixtures prefix lengths with NAL type and RASL metadata.
            Input::Hevc(order, _) | Input::CardGop(order, ..) => verify_hevc_clip_traced(
                entry,
                self.profile,
                vendor,
                device,
                self.config,
                &self.samples::<13>(2)?,
                order,
                self.planar,
                limits,
                picture_status,
            ),
            Input::AvcChain(_) => verify_avc_clip(
                entry,
                vendor,
                device,
                self.config,
                &self.samples::<19>(0)?,
                self.planar,
            ),
        }
    }
}

unsafe fn run(
    get: Option<ash::vk::PFN_vkGetInstanceProcAddr>,
    selector: u32,
    vendor: u32,
    device: u32,
) -> Result<()> {
    if selector == 0 && get.is_none() {
        let dxva = CARD
            .iter()
            .find(|c| matches!(c.kind, Input::DxvaAvc))
            .ok_or("missing DXVA fixture")?;
        match unsafe { dxva.verify(&model::entry(), 0, 0) } {
            Err("no matching hardware adapter") => {
                print("ICD model dxva-avc parameters=matched decoded=0\n")
            }
            Err(reason) => return Err(reason),
            Ok(_) => return Err("unexpected model decode"),
        }
        for clip in CARD
            .iter()
            .filter(|c| matches!(c.kind, Input::CardIdr | Input::CardGop(..)))
        {
            match unsafe { clip.verify(&model::entry(), 0, 0) } {
                Err("no matching hardware adapter") => print(&format!(
                    "ICD model {} large validated decoded=0\n",
                    clip.name
                )),
                Err(reason) => return Err(reason),
                Ok(_) => return Err("unexpected model decode"),
            }
        }
        for clip in &CLIPS {
            if let Input::Idr {
                bytes, controls, ..
            } = clip.kind
            {
                let packet = DxvaPacket::from_mp4(clip.profile, clip.input, 4)?;
                if packet.bytes.as_slice() != bytes || packet.controls.as_slice() != controls {
                    return Err("DXVA bitstream or short slice controls differ");
                }
                print(&format!(
                    "ICD model {} DXVA bytes=matched controls=matched decoded=0\n",
                    clip.name
                ));
                // Use the independent host buffers as D3D11 input. DXVA
                // includes trailing zero fill in the last slice descriptor.
                let imported = Packet::from_dxva(clip.profile, bytes, controls, 256)?;
                let direct = Packet::from_mp4(clip.profile, clip.input, 4, 1)?;
                if imported.offsets != direct.offsets
                    || !imported.bytes.starts_with(&direct.bytes)
                    || imported.bytes[direct.payload_len..].iter().any(|&b| b != 0)
                    || imported.payload_len != bytes.len() + direct.offsets.len()
                    || imported.bytes.len() != imported.payload_len.next_multiple_of(256)
                {
                    return Err("DXVA to Vulkan slice conversion differs");
                }
                print(&format!(
                    "ICD model {} DXVA Vulkan slices=matched decoded=0\n",
                    clip.name
                ));
                if clip.profile == Profile::AvcHigh {
                    let picture = Config::avcc(clip.config)?
                        .idr(clip.input, 1)?
                        .dxva_avc_picture(0, 1)?;
                    if &picture.parameters != fixture!("avc", ".picture") {
                        return Err("DXVA AVC picture differs from FFmpeg reference");
                    }
                    if picture.matrix != [16; 224] {
                        return Err("DXVA AVC matrix is not flat");
                    }
                    submit::check([
                        (0, &picture.parameters, fixture!("avc", ".picture")),
                        (4, &picture.matrix, &[16; 224]),
                        (5, &packet.controls, controls),
                        (6, &packet.bytes, bytes),
                    ])?;
                    print("ICD model avc DXVA picture=1040 matrix=224 matched decoded=0\n");
                } else {
                    let expected = match clip.profile {
                        Profile::HevcMain => fixture!("hevc", ".picture"),
                        Profile::HevcMain10 => fixture!("main10", ".picture"),
                        _ => return Err("unsupported HEVC fixture"),
                    };
                    let picture = Config::hvcc(clip.config)?
                        .idr(clip.input, 1)?
                        .dxva_hevc_picture(0, 1)?;
                    if &picture != expected {
                        return Err("DXVA HEVC picture differs from FFmpeg reference");
                    }
                    submit::check([
                        (0, &picture, expected),
                        (5, &packet.controls, controls),
                        (6, &packet.bytes, bytes),
                    ])?;
                    print(&format!(
                        "ICD model {} DXVA picture=232 matched decoded=0\n",
                        clip.name
                    ));
                }
                print(&format!(
                    "ICD model {} D3D11 submission=matched short=aborted decoded=0\n",
                    clip.name
                ));
            }
            if let Input::Hevc(order, planes) = clip.kind {
                submit::hevc::run(clip, order, planes, 0, None)?;
                submit::hevc::run(clip, order, planes, 1, None)?;
                submit::hevc::run(clip, order, planes, 2, None)?;
                print(&format!(
                    "ICD model {} replay frames=18 feedback=continuous decoded=0\n",
                    clip.name
                ));
                print(&format!(
                    "ICD model {} CRA frames=5 skipped=3 eos=drained decoded=0\n",
                    clip.name
                ));
                print(&format!(
                    "ICD model {} D3D11 frames=13 order=matched short=aborted decoded=0\n",
                    clip.name
                ));
            }
            if matches!(clip.kind, Input::AvcChain(_)) {
                // Remove frame 15 before the wrap. Even a loader with no
                // adapters must see a framing error before enumeration.
                let mut packets = clip.samples::<19>(0)?;
                submit::check_chain(clip.config, &packets, fixture!("avcp", ".dxchain"))?;
                print("ICD model avcp DXVA frames=19 wrap=1 gap=rejected decoded=0\n");
                print("ICD model avcp replay frames=38 eos=2 feedback=continuous decoded=0\n");
                packets.copy_within(16.., 15);
                let result = unsafe {
                    verify_avc_clip(
                        &model::entry(),
                        0,
                        0,
                        clip.config,
                        &packets[..18],
                        &clip.planar[..18 * 128 * 96 * 3 / 2],
                    )
                };
                if !matches!(result, Err("unexpected AVC frame number")) {
                    return Err("missing AVC frame reached device selection");
                }
                print("ICD model avcp gap rejected before enumeration\n");
            }
            // SAFETY: local dispatch only, no physical devices.
            match unsafe { clip.verify(&model::entry(), 0, 0) } {
                Err("no matching hardware adapter") => {
                    print(&format!("ICD model {} rejected decoded=0\n", clip.name))
                }
                _ => return Err("unexpected model result"),
            }
        }
        return Ok(());
    }
    let clip = selector
        .checked_sub(1)
        .and_then(|i| CARD.get(i as usize))
        .ok_or("invalid clip")?;
    let (frames, samples) = match clip.kind {
        Input::CardIdr => (1, 320 * 192 * 3 / 2),
        Input::CardGop(_, w, h) => (13, 13 * w * h * 3 / 2),
        Input::Idr { .. } | Input::DxvaAvc => (1, 126 * 94 * 3 / 2),
        Input::Hevc(..) => (13, 13 * 128 * 96 * 3 / 2),
        Input::AvcChain(_) => (19, 19 * 128 * 96 * 3 / 2),
    };
    let name = clip.name;
    let entry = unsafe {
        ash::Entry::from_static_fn(ash::StaticFn {
            get_instance_proc_addr: get.ok_or("no ICD resolver")?,
        })
    };
    print(&format!(
        "ICD {} selected {:04x}:{:04x}\n",
        name, vendor, device
    ));
    let start = if matches!(clip.kind, Input::CardGop(..)) {
        windows::counter()?
    } else {
        0
    };
    let proof = unsafe { clip.verify(&entry, vendor, device)? };
    if let Input::CardGop(_, width, height) = clip.kind {
        let elapsed = windows::counter()?
            .checked_sub(start)
            .ok_or("clock reversed")?;
        let milli = windows::fps_milli(frames, elapsed)?;
        print(&format!(
            "ICD {name} {width}x{height} verification_fps={}.{:03}\n",
            milli / 1000,
            milli % 1000
        ));
    }
    if (proof.vendor, proof.device, proof.samples) != (vendor, device, samples) {
        return Err("wrong device or incomplete clip");
    }
    print(&format!(
        "PROOF {} card \"{}\" {:04x}:{:04x}\nPROOF {} matched={} decoded={frames}\nPROOF {} PASS\n",
        name, proof.name, vendor, device, name, proof.samples, name
    ));
    Ok(())
}

/// # Safety
/// The diagnostic service supplies its negotiated ICD resolver for the
/// lifetime of this process. It must exit after this single comparison,
/// including when a fence was never confirmed. Null selects the model only.
#[no_mangle]
pub unsafe extern "C" fn anyos_video_clip(
    get: Option<ash::vk::PFN_vkGetInstanceProcAddr>,
    selector: u32,
    vendor: u32,
    device: u32,
) -> i32 {
    if let Err(reason) = unsafe { run(get, selector, vendor, device) } {
        print("ICD FAIL ");
        print(reason);
        print("\n");
        return 1;
    }
    0
}
