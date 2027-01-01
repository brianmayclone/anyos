// SPDX-License-Identifier: MIT
//! Isolated WXE diagnostic. No driver is opened without explicit arguments.
#![no_std]
extern crate alloc;
use alloc::format;
use libvideo_gpu::{verify_hevc_clip, verify_idr, Profile, Proof};
use windows::print;
mod model;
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

struct Clip {
    name: &'static str,
    profile: Profile,
    config: &'static [u8],
    input: &'static [u8],
    order: Option<&'static [u8]>,
    planar: &'static [u8],
}

macro_rules! fixture {
    ($name:literal, $suffix:literal) => {
        include_bytes!(concat!(env!("VIDEO_FIXTURES"), "/", $name, $suffix))
    };
}
macro_rules! clip {
    ($name:literal, $profile:expr, $input:literal, $reference:literal, $order:expr) => {
        Clip {
            name: $name,
            profile: $profile,
            config: fixture!($name, ".cfg"),
            input: fixture!($name, $input),
            order: $order,
            planar: fixture!($name, $reference),
        }
    };
    ($name:literal, $profile:expr, idr) => {
        clip!($name, $profile, ".nal", ".yuv", None)
    };
    ($name:literal, $profile:expr, gop) => {
        clip!(
            $name,
            $profile,
            ".gop",
            ".planar",
            Some(fixture!($name, ".order"))
        )
    };
}
const CLIPS: [Clip; 5] = [
    clip!("og8", Profile::HevcMain, gop),
    clip!("og10", Profile::HevcMain10, gop),
    clip!("avc", Profile::AvcHigh, idr),
    clip!("hevc", Profile::HevcMain, idr),
    clip!("main10", Profile::HevcMain10, idr),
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
    unsafe fn verify(&self, entry: &ash::Entry, vendor: u32, device: u32) -> Result<Proof> {
        let Some(order) = self.order else {
            return unsafe {
                verify_idr(
                    entry,
                    self.profile,
                    vendor,
                    device,
                    self.config,
                    self.input,
                    self.planar,
                )
            };
        };
        let mut data = self.input;
        let mut samples: [&[u8]; 13] = [&[]; 13];
        for sample in &mut samples {
            let [_, _, a, b, c, d, rest @ ..] = data else {
                return Err("truncated clip");
            };
            let len = u32::from_le_bytes([*a, *b, *c, *d]) as usize;
            (*sample, data) = rest.split_at_checked(len).ok_or("short sample")?;
        }
        if !data.is_empty() {
            return Err("extra clip bytes");
        }
        verify_hevc_clip(
            entry,
            self.profile,
            vendor,
            device,
            self.config,
            &samples,
            order,
            self.planar,
        )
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
    let (frames, samples) = if clip.order.is_some() {
        (13, 13 * 128 * 96 * 3 / 2)
    } else {
        (1, 126 * 94 * 3 / 2)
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
