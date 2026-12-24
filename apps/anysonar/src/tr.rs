//! Shown texts in the language of the system.
//!
//! The source holds English texts. `gfx::Fb` looks them up when it measures and
//! draws, so a plain text needs nothing else. Texts put together from parts go
//! through `tr!`, which looks up the sentence and every part of it. Never use it
//! for addresses, paths, file contents or anything another program reads.

use alloc::string::String;
use core::fmt::Arguments;

#[cfg(not(test))]
pub use anyos_std::i18n::t;

/// The host tests run without translation files.
#[cfg(test)]
pub fn t(key: &str) -> &str {
    key
}

/// Fill the `{}` places of a translated sentence with translated parts.
pub fn fill(key: &str, args: &[Arguments<'_>]) -> String {
    let mut out = String::new();
    let mut args = args.iter();
    for (i, part) in t(key).split("{}").enumerate() {
        if i > 0 {
            if let Some(arg) = args.next() {
                out.push_str(t(&alloc::format!("{}", arg)));
            }
        }
        out.push_str(part);
    }
    out
}

/// `format!` for shown texts. Places are always `{}`; numbers that need a
/// certain form are passed as `format_args!("{:.1}", x)`.
macro_rules! tr {
    ($key:literal $(, $arg:expr)* $(,)?) => {
        $crate::tr::fill($key, &[$(::core::format_args!("{}", $arg)),*])
    };
}
