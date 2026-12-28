// SPDX-License-Identifier: MIT
//! The identifier under which the system keeps what the user decided about an
//! app. A bundle writes it itself, so it is only text until it went through
//! here: it becomes part of a path and has to fit into the record of a thread.
//!
//! Most identifiers stay as they are. One that is too long or holds other
//! characters, such as a folder name with spaces, becomes a readable start, a
//! `~` and a part of its SHA-256. No bundle can declare the result, because `~`
//! is not among the characters that stay.
use crate::crypto::sha256::sha256_hex;
use alloc::string::String;

/// What fits into `Thread::app_id`, which ends with a 0.
const MOST: usize = 63;
const DIGITS: usize = 32;

/// The identifier for what a bundle calls itself.
pub fn declared(text: &str) -> String {
    let dots = text.bytes().all(|b| b == b'.');
    if !dots && text.len() <= MOST && text.bytes().all(plain) {
        return String::from(text);
    }
    let mut id: String = text.chars().take(MOST - DIGITS - 1).map(|c| if c.is_ascii() && plain(c as u8) { c } else { '_' }).collect();
    id.push('~');
    id.extend(sha256_hex(text.as_bytes())[..DIGITS].iter().map(|&b| b as char));
    id
}

/// The same for text that can be an identifier of `declared` already, as the
/// question to the user and Settings hand it back.
pub fn known(text: &str) -> String {
    let made = text.len() <= MOST && text.split_once('~').is_some_and(|(start, digits)| {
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
    for text in ["../x~00000000000000000000000000000000", "x~../../../../../../../../../../../ab", "x~0"] {
        ctx.expect_true(known(text) != text, "what only looks like one of these is converted");
    }
}
