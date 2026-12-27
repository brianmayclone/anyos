// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT

//! Which names scripts may give to elements and attributes (DOM §1.4, HTML §4.13.3).

use super::window::exception;
use libjs::{JsValue, Vm};

/// What ends a name in markup.
fn ends_name(c: char) -> bool {
    matches!(c, '\t' | '\n' | '\x0c' | '\r' | ' ' | '\0' | '/' | '>')
}

pub(super) fn element(name: &str) -> bool {
    let Some(first) = name.chars().next() else { return false };
    if first.is_ascii_alphabetic() {
        return !name.contains(ends_name);
    }
    (matches!(first, ':' | '_') || !first.is_ascii())
        && name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | ':' | '_') || !c.is_ascii())
}

pub(super) fn attribute(name: &str) -> bool {
    !name.is_empty() && !name.contains(|c| ends_name(c) || c == '=')
}

/// Names with a hyphen that SVG and MathML had first.
const TAKEN: [&str; 8] = [
    "annotation-xml", "color-profile", "font-face", "font-face-src",
    "font-face-uri", "font-face-format", "font-face-name", "missing-glyph",
];

pub(super) fn custom_element(name: &str) -> bool {
    name.starts_with(|c: char| c.is_ascii_lowercase())
        && name.contains('-')
        && !name.contains(|c: char| ends_name(c) || c.is_ascii_uppercase())
        && !TAKEN.contains(&name)
}

/// Throws and returns true unless the name is `valid`.
pub(super) fn refused(vm: &mut Vm, name: &str, valid: bool) -> bool {
    if !valid {
        let message = alloc::format!("'{name}' is not a valid name.");
        exception::throw(vm, "InvalidCharacterError", &message);
    }
    !valid
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_follow_the_standard() {
        for name in ["a", "my-card", "svg:g", "_x", ":a", "é", "a@b"] {
            assert!(element(name), "{name}");
        }
        for name in ["", "1x", "a b", "<div>", "a/", "-a", "_a@"] {
            assert!(!element(name), "{name}");
        }
        for name in ["a", "@click", ":key", "1", "x.y", "[a]"] {
            assert!(attribute(name), "{name}");
        }
        for name in ["", "a b", "a=b", "a>", "a/b"] {
            assert!(!attribute(name), "{name}");
        }
        assert!(custom_element("my-card") && custom_element("a-") && custom_element("x-é"));
        for name in ["card", "My-card", "my-Card", "1-a", "font-face", "a b-c", ""] {
            assert!(!custom_element(name), "{name}");
        }
    }
}
