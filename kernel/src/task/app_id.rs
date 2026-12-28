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
use alloc::{format, string::String};

/// What fits into `Thread::app_id`, which ends with a 0.
const MOST: usize = 63;
const DIGITS: usize = 32;

/// The identifier of a bundle or of a single program at `path`, which calls
/// itself `name`.
pub fn of(path: &str, name: &str) -> String {
    if vfs::fixed_place(path) { declared(name) } else { of_place(path) }
}

/// The identifier of whatever is at `path`, however it calls itself. Programs
/// of other systems always have this one.
pub fn of_place(path: &str) -> String {
    let path = real_path(path);
    let name = path.rsplit('/').next().unwrap_or("");
    made(name.strip_suffix(".app").unwrap_or(name), "~~", &path)
}

/// Without links, as far as the path exists.
pub fn real_path(path: &str) -> String {
    let mut path = vfs::path::normalize_path(path);
    let (mut end, mut links) = (0, 0);
    while end < path.len() {
        end = path[end + 1..].find('/').map_or(path.len(), |at| end + 1 + at);
        let Ok(target) = vfs::readlink(&path[..end]) else { continue };
        links += 1;
        if links > 16 {
            break;
        }
        let folder = &path[..path[..end].rfind('/').unwrap_or(0)];
        let target = if target.starts_with('/') { target } else { format!("{folder}/{target}") };
        path = vfs::path::normalize_path(&format!("{target}{}", &path[end..]));
        end = 0;
    }
    path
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
    ctx.expect_true(of("/Applications/One.app", "org.example.one") == "org.example.one", "the system vouches for its folders");
    ctx.expect_true(of("/System/bin/vncd", "vncd") == "vncd", "also for single programs");
    for path in [one, "/tmp/One.app", "/System/shared/One.app", "/System/var/lxe/rootfs/home/a/vncd", "/Applications/../Users/a/One.app"] {
        let id = of(path, "org.example.one");
        ctx.expect_true(id != "org.example.one" && id.len() <= MOST && known(&id) == id, path);
    }
    ctx.expect_true(of(one, "x") == of("/Users/./a//One.app", "y") && of(one, "x") == known(one), "one place, one identifier");
    ctx.expect_true(of(one, "x") != of(two, "x"), "two places, two identifiers");
    ctx.expect_true(declared(one) != known(one), "nobody can declare a place");
    for text in ["../x~00000000000000000000000000000000", "x~../../../../../../../../../../../ab", "x~0"] {
        ctx.expect_true(known(text) != text, "what only looks like one of these is converted");
    }
}
