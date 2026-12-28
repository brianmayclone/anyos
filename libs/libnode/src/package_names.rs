//! Names from a registry become names of files. They come from strangers.

/// One name of a file or folder: a version, a command or a part of a package
/// name. It does not begin with a dot, so that `.bin` and `.cache` stay ours.
pub fn is_part(name: &str) -> bool {
    !name.is_empty() && !name.starts_with('.') && !name.contains(|c: char| matches!(c, '/' | '\\' | ':') || c.is_control())
}

/// `NAME` or `@SCOPE/NAME`
pub fn is_package(name: &str) -> bool {
    match name.strip_prefix('@') {
        Some(scoped) => scoped.split_once('/').is_some_and(|(scope, name)| is_part(scope) && is_part(name)),
        None => is_part(name),
    }
}
