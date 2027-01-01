// SPDX-License-Identifier: MIT
//! Isolated WXE diagnostic. No driver is opened without explicit arguments.
#![no_std]
extern crate alloc;
use alloc::format;
use libvideo_gpu::config::Config;
use libvideo_gpu::packet::DxvaPacket;
use libvideo_gpu::{verify_avc_clip, verify_hevc_clip, verify_idr, Profile, Proof};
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
}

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

/// Return a one-based selector before the service opens a driver.
/// # Safety
/// The service passes the readable first token of its command line.
#[no_mangle]
pub unsafe extern "C" fn anyos_video_select(name: *const u8, len: usize) -> u32 {
    let token = unsafe { core::slice::from_raw_parts(name, len) };
    CLIPS
        .iter()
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
            Input::Idr { .. } => verify_idr(
                entry,
                self.profile,
                vendor,
                device,
                self.config,
                self.input,
                self.planar,
            ),
            // Only the HEVC fixtures prefix lengths with NAL type and RASL metadata.
            Input::Hevc(order, _) => verify_hevc_clip(
                entry,
                self.profile,
                vendor,
                device,
                self.config,
                &self.samples::<13>(2)?,
                order,
                self.planar,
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
        .and_then(|i| CLIPS.get(i as usize))
        .ok_or("invalid clip")?;
    let (frames, samples) = match clip.kind {
        Input::Idr { .. } => (1, 126 * 94 * 3 / 2),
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
    let proof = unsafe { clip.verify(&entry, vendor, device)? };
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
