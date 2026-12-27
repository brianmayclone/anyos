//! ISO files open like a disc: as a drive in the sidebar and on the desktop.
#[cfg(not(test))]
use alloc::{format, string::String};
#[cfg(not(test))]
use anyos_std::fs;

pub fn is_image(name: &str) -> bool {
    name.rsplit_once('.').is_some_and(|(stem, ext)| !stem.is_empty() && ext.eq_ignore_ascii_case("iso"))
}

/// The name of the drive. Names like "disk1" belong to real drives.
fn title(name: &str) -> &str {
    let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem).trim();
    let drive = stem.get(..4).is_some_and(|start| start.eq_ignore_ascii_case("disk"))
        && stem[4..].starts_with(|c: char| c.is_ascii_digit());
    if drive || matches!(stem, "" | "." | "..") || stem.starts_with("SMB-private-") { "CD" } else { stem }
}

/// Mount the image and return its folder, or say why that is not possible.
#[cfg(not(test))]
pub fn open(path: &str) -> Result<String, &'static str> {
    let title = title(path.rsplit('/').next().unwrap_or(path));
    for number in 1..100 {
        let target = if number == 1 { format!("/Volumes/{title}") } else { format!("/Volumes/{title} {number}") };
        // Not over a folder that is already there.
        if fs::stat(&target, &mut [0; 7]) == 0 {
            continue;
        }
        return match fs::mount_image(&target, path) {
            Ok(()) => Ok(target),
            // Also taken when somebody else uses the name.
            Err(17) => continue,
            Err(13) => Err("You do not have permission to open this disc image."),
            Err(5) => Err("This disc image is damaged or incomplete."),
            Err(95) => Err("anyOS cannot read this type of disc image."),
            Err(28) => Err("This disc image has too many files."),
            Err(24) => Err("Too many disc images are open. Eject one first."),
            Err(_) => Err("The disc image could not be opened."),
        };
    }
    Err("Too many disc images are open. Eject one first.")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_of_images() {
        assert!(is_image("Setup.ISO") && is_image("a.b.iso"));
        assert!(!is_image("iso") && !is_image(".iso") && !is_image("a.iso.txt"));
        assert_eq!(title("My Disc 1.2.iso"), "My Disc 1.2");
        assert_eq!(title("disk1.iso"), "CD");
        assert_eq!(title("Diskette.iso"), "Diskette");
    }
}
