//! Path manipulation utilities -- normalize, parent, and filename extraction.

use alloc::borrow::Cow;
use alloc::string::String;
use alloc::vec::Vec;

/// Normalize a path by resolving `.` and `..` components.
/// Returns an absolute path if the input was absolute, otherwise relative.
///
/// Fast path: if the path contains no `.` or `..`, avoids Vec allocation entirely.
pub fn normalize(path: &str) -> String {
    normalize_borrowed(path).into_owned()
}

/// The path of a program that is started, without `.` and `..`, so that every
/// check sees the file that really starts. A name without a folder stays as it
/// is: a program of the current folder must not take its place.
pub(crate) fn of_program(path: &str) -> Cow<'_, str> {
    if path.starts_with('/') { normalize_borrowed(path) } else { Cow::Borrowed(path) }
}

/// Borrow an already canonical path for lookups that do not retain it.
pub(crate) fn normalize_borrowed(path: &str) -> Cow<'_, str> {
    let absolute = path.starts_with('/');

    // Fast path: simple paths without . or .. (common case ~90% of opens)
    if !path.contains("/.") && !path.contains("//") && !path.starts_with('.') {
        // No normalization needed — just trim trailing slash
        let trimmed = path.trim_end_matches('/');
        if trimmed.is_empty() {
            return Cow::Borrowed("/");
        }
        return Cow::Borrowed(trimmed);
    }

    // Slow path: resolve . and .. with Vec
    let mut components: Vec<&str> = Vec::new();

    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                if !components.is_empty() {
                    components.pop();
                }
            }
            other => components.push(other),
        }
    }

    let mut result = String::new();
    if absolute {
        result.push('/');
    }
    for (i, comp) in components.iter().enumerate() {
        if i > 0 {
            result.push('/');
        }
        result.push_str(comp);
    }

    if result.is_empty() {
        Cow::Borrowed("/")
    } else {
        Cow::Owned(result)
    }
}

/// Whether `path` lies below `folder` on a volume that folds case. A folder
/// moved below itself would be cut off with everything in it.
pub(crate) fn below_any_case(path: &str, folder: &str) -> bool {
    let (path, folder) = (path.as_bytes(), folder.trim_end_matches('/').as_bytes());
    path.get(folder.len()) == Some(&b'/') && path[..folder.len()].eq_ignore_ascii_case(folder)
}

/// Get the parent directory of a path
pub fn parent(path: &str) -> &str {
    match path.rfind('/') {
        Some(0) => "/",
        Some(pos) => &path[..pos],
        None => ".",
    }
}

/// Get the file name from a path
pub fn filename(path: &str) -> &str {
    match path.rfind('/') {
        Some(pos) => &path[pos + 1..],
        None => path,
    }
}
