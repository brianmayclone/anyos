// SPDX-License-Identifier: MIT
//! The identifier under which the system keeps what the user decided about an
//! app. A bundle writes it itself, so it is only text until it went through
//! here: it becomes part of a path and has to fit into the record of a thread.
//!
//! Most identifiers stay as they are. One that is too long or holds other
//! characters, such as a folder name with spaces, becomes a readable start, a
//! `~` and a part of its SHA-256. No bundle can declare the result, because `~`
//! is not among the characters that stay. An identifier made from a place has
//! two of them: keyringd takes over what older versions kept for the others.
//!
//! Only administrators put something into the folders of the system, so there
//! an identifier can be trusted. Anywhere else it is just a claim: what counts
//! for those programs is where they are, see `of_place`.
use crate::crypto::sha256::sha256_hex;
use crate::fs::vfs;
use alloc::{string::String, vec::Vec};

/// What fits into `Thread::app_id`, which ends with a 0.
const MOST: usize = 63;
const DIGITS: usize = 32;

/// The identifier of a bundle or of a single program at `path`, a path without
/// links. `id` is what a bundle calls itself, others have the name of the file.
pub fn of(path: &str, id: Option<&str>) -> String {
    if !vfs::fixed_place(path) {
        return of_loaded(&vfs::path::normalize_path(path));
    }
    match id {
        Some(id) => declared(id),
        None => {
            let name = name_on_disk(path);
            declared(name.strip_suffix(".app").unwrap_or(&name))
        }
    }
}

/// The name of a file as its folder has it, however the caller wrote it.
fn name_on_disk(path: &str) -> String {
    let (folder, name) = path.rsplit_once('/').unwrap_or(("", path));
    // Most starts are from there, and these names have no capital letters.
    if folder == "/System/bin" && !name.bytes().any(|b| b.is_ascii_uppercase()) {
        return name.into();
    }
    let all = vfs::read_dir(if folder.is_empty() { "/" } else { folder }).unwrap_or_default();
    all.into_iter().find(|entry| entry.name.eq_ignore_ascii_case(name)).map_or_else(|| name.into(), |entry| entry.name)
}

/// The identifier of whatever is at `path`, however it calls itself.
pub fn of_place(path: &str) -> String {
    of_loaded(&real_path(path))
}

/// The same for a program that was loaded with this path. It does not follow
/// links again: they could lead to another program by now. Programs of other
/// systems always have this identifier.
pub fn of_loaded(path: &str) -> String {
    let path = one_spelling(path);
    let name = path.rsplit('/').next().unwrap_or("");
    made(name.strip_suffix(".app").unwrap_or(name), "~~", &path)
}

/// The disk does not tell capital from small letters, so all spellings are one
/// file. Volumes in memory do.
fn one_spelling(path: &str) -> String {
    if vfs::tmpfs::volume(path).is_some() { path.into() } else { crate::fs::exfat::one_spelling(path) }
}

/// Without links, as far as the path exists. Whoever loads a program does it
/// with the result of this: a link could lead elsewhere a moment later.
pub fn real_path(path: &str) -> String {
    let parts = |path: &str| path.split('/').filter(|part| !matches!(*part, "" | ".")).rev().map(String::from).collect::<Vec<_>>();
    // What is left, the next part at the end.
    let mut left = parts(&vfs::path::normalize_path(path));
    let (mut real, mut links) = (String::new(), 0);
    while let Some(part) = left.pop() {
        let folder = real.len();
        if part == ".." {
            // Only from links. The step goes back from where they led.
            real.truncate(real.rfind('/').unwrap_or(0).max(vfs::link_root(&real)));
            continue;
        }
        real.push('/');
        real.push_str(&part);
        // In a circle the rest stays as it is, and nothing can be loaded.
        if links == 16 {
            continue;
        }
        let Ok(target) = vfs::readlink(&real) else { continue };
        links += 1;
        // On another volume and among Linux programs, an absolute one starts at their own root.
        real.truncate(if target.starts_with('/') { vfs::link_root(&real) } else { folder });
        left.extend(parts(&target));
    }
    if real.is_empty() { "/".into() } else { real }
}

/// The identifier for what a bundle calls itself.
fn declared(text: &str) -> String {
    let dots = text.bytes().all(|b| b == b'.');
    if !dots && text.len() <= MOST && text.bytes().all(plain) {
        return String::from(text);
    }
    made(text, "~", text)
}

/// A readable start, the mark and the digits of `whole`.
fn made(start: &str, mark: &str, whole: &str) -> String {
    let mut id: String = start.chars().take(MOST - DIGITS - mark.len()).map(|c| if c.is_ascii() && plain(c as u8) { c } else { '_' }).collect();
    id.push_str(mark);
    id.extend(sha256_hex(whole.as_bytes())[..DIGITS].iter().map(|&b| b as char));
    id
}

/// The same for text that can be an identifier of `declared` already, as the
/// question to the user and Settings hand it back. Settings names a bundle
/// outside the folders of the system by its path.
pub fn known(text: &str) -> String {
    if text.starts_with('/') {
        return of_place(text);
    }
    let made = text.len() <= MOST && text.split_once('~').is_some_and(|(start, digits)| {
        let digits = digits.strip_prefix('~').unwrap_or(digits);
        start.bytes().all(plain) && digits.len() == DIGITS
            && digits.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    });
    if made { String::from(text) } else { declared(text) }
}

fn plain(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_')
}

#[cfg(feature = "kunit")]
pub(crate) fn test(ctx: &mut crate::kunit::TestContext) {
    for id in ["com.anyos.surf", "org.anyos.axe.a_b", "local.my-app", "Surf", "a..b"] {
        ctx.expect_true(declared(id) == id && known(id) == id, id);
    }
    let long = "org.anyos.axe.privacyfriendlyshoppinglist.secuso.org.privacyfriendlyshoppinglist";
    let other = alloc::format!("{long}2");
    let borrowed = declared("My App");
    for text in ["", ".", "..", "../../../etc/x", "a/b", "a\\b", "a\x1Fb", "My App", "Größe", long, &other, &borrowed] {
        let id = declared(text);
        ctx.expect_true(id != text && !id.is_empty() && id.len() <= MOST, "becomes another one that fits");
        ctx.expect_true(id.bytes().all(|b| plain(b) || b == b'~'), "is a plain file name");
        ctx.expect_true(known(&id) == id, "comes back unchanged from the question");
    }
    ctx.expect_true(declared(long) != declared(&other), "long ones that begin alike stay apart");
    ctx.expect_true(declared("My App") != declared("My_App") && declared("a b") != declared("a\tb"), "no two names meet");
    let (one, two) = ("/Users/a/One.app", "/Users/b/One.app");
    let said = Some("org.example.one");
    ctx.expect_true(of("/Applications/One.app", said) == "org.example.one", "the system vouches for its folders");
    ctx.expect_true(of("/Applications/One.app", None) == "One", "a bundle without an identifier has its name");
    ctx.expect_true(of("/System/bin/vncd", None) == "vncd", "also for single programs");
    for path in [one, "/tmp/One.app", "/System/shared/One.app", "/System/var/lxe/rootfs/home/a/vncd", "/Applications/../Users/a/One.app"] {
        let id = of(path, said);
        ctx.expect_true(id != "org.example.one" && id.len() <= MOST && known(&id) == id, path);
    }
    ctx.expect_true(of(one, said) == of("/Users/./a//One.app", None) && of(one, said) == known(one), "one place, one identifier");
    ctx.expect_true(of(one, said) != of(two, said), "two places, two identifiers");
    let windows = "/System/var/wxe/drive_c/Program Files/One/one.exe";
    for path in ["/system/var/wxe/DRIVE_C/program files/ONE/One.EXE", "/System/var/wxe/drive_c/Program Files/one/one.exe"] {
        ctx.expect_true(of_place(path) == of_place(windows), "however it is written, it is the same file");
    }
    ctx.expect_true(of_place("/Users/a/x:y") == of_place("/Users/a/x\u{F03A}y"), "also with what the disk writes instead");
    ctx.expect_true(declared(one) != known(one), "nobody can declare a place");
    for text in ["../x~00000000000000000000000000000000", "x~../../../../../../../../../../../ab", "x~0"] {
        ctx.expect_true(known(text) != text, "what only looks like one of these is converted");
    }
}
