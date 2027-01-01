// SPDX-License-Identifier: MIT
//! Isolated WXE diagnostic. No driver is opened without explicit arguments.
#![no_std]
extern crate alloc;
use alloc::format;
use libvideo_gpu::{verify_hevc_clip, Profile, Proof};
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
    gop: &'static [u8],
    order: &'static [u8],
    planar: &'static [u8],
}

macro_rules! clip {
    ($name:literal,$profile:expr) => {
        Clip {
            name: $name,
            profile: $profile,
            config: include_bytes!(concat!(env!("VIDEO_FIXTURES"), "/", $name, ".cfg")),
            gop: include_bytes!(concat!(env!("VIDEO_FIXTURES"), "/", $name, ".gop")),
            order: include_bytes!(concat!(env!("VIDEO_FIXTURES"), "/", $name, ".order")),
            planar: include_bytes!(concat!(env!("VIDEO_FIXTURES"), "/", $name, ".planar")),
        }
    };
}
const CLIPS: [Clip; 2] = [
    clip!("og8", Profile::HevcMain),
    clip!("og10", Profile::HevcMain10),
];

impl Clip {
    unsafe fn verify(&self, entry: &ash::Entry, vendor: u32, device: u32) -> Result<Proof> {
        let mut data = self.gop;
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
            self.order,
            self.planar,
        )
    }
}

unsafe fn run(
    get: Option<ash::vk::PFN_vkGetInstanceProcAddr>,
    depth: u32,
    vendor: u32,
    device: u32,
) -> Result<()> {
    if depth == 0 && get.is_none() {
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
    let clip = match depth {
        8 => &CLIPS[0],
        10 => &CLIPS[1],
        _ => return Err("invalid clip"),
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
    if (proof.vendor, proof.device, proof.samples) != (vendor, device, 239616) {
        return Err("wrong device or incomplete clip");
    }
    print(&format!(
        "PROOF {} card \"{}\" {:04x}:{:04x}\nPROOF {} matched={} decoded=13\nPROOF {} PASS\n",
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
    depth: u32,
    vendor: u32,
    device: u32,
) -> i32 {
    if let Err(reason) = unsafe { run(get, depth, vendor, device) } {
        print("ICD FAIL ");
        print(reason);
        print("\n");
        return 1;
    }
    0
}
