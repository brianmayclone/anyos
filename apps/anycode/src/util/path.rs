use alloc::string::String;
use alloc::vec::Vec;

pub use anyos_std::path::{basename, extension, join, parent};

/// The absolute path without `.`, `..` and repeated slashes. A relative path
/// starts at the folder `from`.
pub fn normalize(path: &str, from: &str) -> String {
    let base = if path.starts_with('/') { "" } else { from };
    let mut parts: Vec<&str> = Vec::new();
    for part in base.split('/').chain(path.split('/')) {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            _ => parts.push(part),
        }
    }
    let mut out = String::from("/");
    out.push_str(&parts.join("/"));
    out
}

/// Check if a file or directory exists.
pub fn exists(path: &str) -> bool {
    let mut stat = [0u32; 7];
    anyos_std::fs::stat(path, &mut stat) != u32::MAX
}

/// Check if a path is a directory.
pub fn is_directory(path: &str) -> bool {
    let mut stat = [0u32; 7];
    if anyos_std::fs::stat(path, &mut stat) == u32::MAX {
        return false;
    }
    stat[0] == 1
}

#[cfg(test)]
mod tests {
    use super::normalize;

    #[test]
    fn paths_lose_their_detours() {
        assert_eq!(normalize("/home/lxe-0/../pages//x.rs", "/"), "/home/pages/x.rs");
        assert_eq!(normalize("./src/../main.rs", "/home/app/"), "/home/app/main.rs");
        assert_eq!(normalize("/../..", "/home"), "/");
        assert_eq!(normalize("/home/My Files/..a/b", "/"), "/home/My Files/..a/b");
    }
}
