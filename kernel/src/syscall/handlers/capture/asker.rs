// SPDX-License-Identifier: MIT
//! What a question about a recording says about the program that asks.
//!
//! A program can choose the names of its threads, so these say nothing. What
//! counts is the file that the kernel loaded: its name, and also its folder if
//! others than administrators can put something there.
//!
//! macOS, Android and Linux windows ask through a program of the system, which
//! runs no foreign code. It says for whom it asks. Nobody else can do that.
use crate::fs::vfs::{self, AXE_HOST, LXEGUI, MXE_HOST_TOOL};
use crate::syscall::handlers::helpers::copy_user_bytes;
use crate::task::{abi::AbiPersonality, scheduler};
use alloc::{format, string::String};

pub(super) const NAME: usize = 32;
pub(super) const PLACE: usize = 88;
const LINUX: &str = "/System/var/lxe/rootfs";
const WINDOWS: &str = "/System/var/wxe/drive_c";

#[derive(Clone, PartialEq, Eq, Debug)]
pub(super) struct Asker {
    pub name: String,
    /// Empty for what administrators have installed.
    pub place: String,
}

impl Asker {
    /// The calling thread, or whom it asks for. Only a program of the system
    /// can ask for others: `value` bytes at `arg`, or without them the process
    /// `arg`. `None` if that makes no sense.
    pub fn current(arg: u64, value: u32) -> Option<Self> {
        let image = scheduler::current_system_image();
        match (image, arg, value) {
            (MXE_HOST_TOOL, 1.., 0) => {
                let (place, abi) = scheduler::thread_origin(u32::try_from(arg).ok()?)?;
                (abi == AbiPersonality::MacX86_64).then(|| Self::of(&place, abi))
            }
            // A helper does not know whose windows it shows.
            (MXE_HOST_TOOL, ..) => Some(Self { name: "macOS".into(), place: "?".into() }),
            (AXE_HOST | LXEGUI, 1.., 1..=512) => {
                let bytes = copy_user_bytes(arg, value as usize, 512)?;
                let text = core::str::from_utf8(&bytes).ok()?;
                if image == LXEGUI {
                    return Some(Self::of(&format!("{LINUX}/{}", text.trim_start_matches('/')), AbiPersonality::LinuxX86_64));
                }
                let (name, package) = text.rsplit_once('\n')?;
                Some(Self { name: name.into(), place: format!("Android {package}") })
            }
            _ => {
                let (place, abi) = scheduler::thread_origin(scheduler::current_tid())?;
                Some(Self::of(&place, abi))
            }
        }
    }

    fn of(file: &str, abi: AbiPersonality) -> Self {
        // An application is one thing, whatever in it has been started.
        let app = file.match_indices(".app").map(|(at, _)| at + 4).find(|&end| matches!(file.as_bytes().get(end), None | Some(b'/')));
        let whole = app.map_or(file, |end| &file[..end]);
        let (folder, name) = whole.rsplit_once('/').unwrap_or(("", whole));
        let name = String::from(name.strip_suffix(".app").unwrap_or(name));
        let place = if let Some(inside) = below(folder, LINUX).filter(|_| abi.is_linux()) {
            format!("Linux {inside}/")
        } else if let Some(inside) = below(folder, WINDOWS) {
            format!("Windows C:{}\\", inside.replace('/', "\\"))
        } else if vfs::fixed_place(file) {
            String::new()
        } else {
            format!("{folder}/")
        };
        Self { name, place }
    }

    /// For the monitor. A long place keeps its beginning: that part says who
    /// can write there.
    pub fn fill(&self, name: &mut [u8], place: &mut [u8]) {
        for (text, out) in [(&self.name, name), (&self.place, place)] {
            let mut n = text.len().min(out.len() - 1);
            while !text.is_char_boundary(n) {
                n -= 1;
            }
            out[..n].copy_from_slice(&text.as_bytes()[..n]);
        }
    }
}

/// Name and place of a program for a question. The place is empty for what
/// administrators have installed.
pub(crate) fn describe(file: &str) -> (String, String) {
    let linux = below(file, LINUX).is_some();
    let asker = Asker::of(file, if linux { AbiPersonality::LinuxX86_64 } else { AbiPersonality::AnyOs });
    (asker.name, asker.place)
}

/// The part of `folder` behind `root`, if it is that folder or lies in it.
fn below<'a>(folder: &'a str, root: &str) -> Option<&'a str> {
    let (start, rest) = (folder.get(..root.len())?, folder.get(root.len()..)?);
    (start.eq_ignore_ascii_case(root) && (rest.is_empty() || rest.starts_with('/'))).then_some(rest)
}

/// The program of the calling process in one line, for questions with less
/// room: its name, or where it is if anybody could have put it there.
pub(crate) fn short() -> [u8; NAME] {
    let mut out = [0; NAME];
    if let Some(asker) = Asker::current(0, 0) {
        let line = if asker.place.is_empty() { asker.name } else { format!("{}{}", asker.place, asker.name) };
        Asker { name: line, place: String::new() }.fill(&mut out, &mut [0]);
    }
    out
}

#[cfg(feature = "kunit")]
pub(crate) fn test(ctx: &mut crate::kunit::TestContext) {
    use AbiPersonality::*;
    for (file, abi, name, place) in [
        ("/Applications/Settings.app", AnyOs, "Settings", ""),
        ("/Applications/Management/LXE Manager.app/LXE Manager", AnyOs, "LXE Manager", ""),
        ("/System/bin/record", AnyOs, "record", ""),
        ("/Users/a/Settings.app/Settings", AnyOs, "Settings", "/Users/a/"),
        ("/Users/a/x.apps/tool", AnyOs, "tool", "/Users/a/x.apps/"),
        ("/tmp/Settings", AnyOs, "Settings", "/tmp/"),
        ("/System/var/lxe/rootfs/usr/bin/obs", LinuxX86_64, "obs", "Linux /usr/bin/"),
        ("/System/var/wxe/drive_c/Program Files/obs/obs64.exe", WindowsX86_64, "obs64.exe", "Windows C:\\Program Files\\obs\\"),
        ("/system/var/wxe/Drive_C/a.exe", WindowsX86_64, "a.exe", "Windows C:\\"),
        ("/System/var/wxe/drive_cX/a.exe", WindowsX86_64, "a.exe", "/System/var/wxe/drive_cX/"),
        ("/System/var/lxe/rootfs2/a", LinuxX86_64, "a", "/System/var/lxe/rootfs2/"),
        ("/Applications/OBS.app/Contents/MacOS/OBS", MacX86_64, "OBS", ""),
        ("/Users/a/OBS.app/Contents/Helper.app/Contents/MacOS/h", MacX86_64, "OBS", "/Users/a/"),
    ] {
        ctx.expect_true(Asker::of(file, abi) == Asker { name: name.into(), place: place.into() }, file);
    }
    let long = Asker { name: "ü".repeat(20), place: "/Users/a/".repeat(20) };
    let (mut name, mut place) = ([0; NAME], [0; PLACE]);
    long.fill(&mut name, &mut place);
    ctx.expect_true(core::str::from_utf8(&name[..30]).is_ok() && name[30..] == [0; 2], "a name ends with a whole character");
    ctx.expect_true(place.starts_with(b"/Users/a/") && place[PLACE - 1] == 0, "the beginning of a place counts");
}
