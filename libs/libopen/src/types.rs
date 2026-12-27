//! What programs say about the files they open. confd reads it from the
//! bundles with this, see `docs/file-types.md`.
use alloc::{format, string::String, vec::Vec};

/// The longest list of types that is stored for one program.
pub const OPENS_MAX: usize = 16 * 1024;
/// Everything about the opening of files is below this path in confd.
pub const ROOT: &str = "files";
pub const PROGRAMS: &str = "files/programs";

/// Nobody writes the records of programs directly.
pub fn is_guarded(path: &str) -> bool {
    path == ROOT || path == PROGRAMS || path.starts_with("files/programs/")
}

/// Registrations can move whole folders, so they stay out completely.
pub fn is_guarded_namespace(namespace: &str) -> bool {
    namespace == ROOT || namespace.starts_with("files/")
}

/// How well a program fits a file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Fit {
    No,
    /// It takes every file. That is only a suggestion.
    Any,
    /// It names the type.
    Type,
}

/// The entries of `opens=` in lower case, without broken ones.
pub fn clean(list: &str) -> String {
    let mut out = String::new();
    for entry in list.split_whitespace() {
        let entry = entry.to_ascii_lowercase();
        let good = match entry.strip_prefix('.') {
            _ if entry == "*" => true,
            Some(rest) => {
                let (ending, mime) = rest.split_once('=').map_or((rest, None), |(e, m)| (e, Some(m)));
                is_ending(ending.strip_suffix('/').unwrap_or(ending)) && mime.is_none_or(is_mime)
            }
            None => is_mime(&entry),
        };
        if good && out.len() + entry.len() < OPENS_MAX {
            if !out.is_empty() {
                out.push(' ');
            }
            out.push_str(&entry);
        }
    }
    out
}

/// Whether `opens` names folders with this ending as documents: `.rtfd/`.
pub fn fits_folder(opens: &str, ending: &str) -> bool {
    !ending.is_empty()
        && opens.split(' ').any(|entry| {
            let name = entry.split('=').next().unwrap_or(entry);
            name.strip_prefix('.').and_then(|name| name.strip_suffix('/')) == Some(ending)
        })
}

/// Files that install or start programs always go to the same place. No
/// program can put itself in between.
pub fn is_fixed(ending: &str) -> bool {
    const FIXED: [&str; 15] = [
        "exe", "msi", "msix", "appx", "lnk", "dmg", "pkg", "deb", "rpm", "appimage", "apk", "apks", "apkm", "xapk",
        "anypkg",
    ];
    FIXED.iter().any(|fixed| ending.eq_ignore_ascii_case(fixed))
}

/// `opens` comes from `clean`, `ending` and `mime` are in lower case or empty.
pub fn fit(opens: &str, ending: &str, mime: &str) -> Fit {
    let one = |entry: &str| {
        let (left, right) = match entry.strip_prefix('.') {
            Some(rest) => rest.split_once('=').unwrap_or((rest, "")),
            None => ("", entry),
        };
        if entry == "*" {
            Fit::Any
        } else if !left.is_empty() && left == ending || !right.is_empty() && right == mime {
            Fit::Type
        } else {
            Fit::No
        }
    };
    opens.split(' ').map(one).max().unwrap_or(Fit::No)
}

/// The endings of files that `opens` names, without folders.
pub fn endings(opens: &str) -> impl Iterator<Item = String> + '_ {
    opens.split(' ').filter_map(|entry| {
        let name = entry.strip_prefix('.')?.split('=').next()?;
        (!name.ends_with('/')).then(|| name.into())
    })
}

/// Whether an ending can be stored.
pub fn is_ending(ending: &str) -> bool {
    ending.len() <= 32 && is_name(ending)
}

pub fn is_mime(mime: &str) -> bool {
    mime.len() <= 128 && mime.split_once('/').is_some_and(|(kind, sub)| is_name(kind) && is_name(sub))
}

fn is_name(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-' | b'+'))
}

/// The name of a bundle's record.
pub fn key(bundle: &str) -> String {
    let hash = bundle.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3));
    format!("{hash:016x}")
}

/// A value from `Info.conf`.
pub fn info<'a>(text: &'a str, name: &str) -> Option<&'a str> {
    let line = |line: &'a str| line.trim().strip_prefix(name)?.trim_start().strip_prefix('=');
    text.lines().find_map(line).map(str::trim).filter(|value| !value.is_empty())
}

/// Whether `path` is a bundle below `folder`, written without detours.
pub fn is_bundle_in(path: &str, folder: &str) -> bool {
    let rest = path.strip_prefix(folder).and_then(|rest| rest.strip_prefix('/'));
    rest.is_some_and(|rest| {
        let mut parts: Vec<&str> = rest.split('/').collect();
        let last = parts.pop().unwrap_or("");
        last.len() > 4
            && last.ends_with(".app")
            && !path.contains(|c: char| c.is_control())
            && parts.iter().all(|part| !matches!(*part, "" | "." | "..") && !part.ends_with(".app"))
    })
}

/// Endings with their MIME types. The first ending of a type is the usual one.
const MIMES: &[(&str, &str)] = &[
    ("txt", "text/plain"), ("log", "text/plain"), ("md", "text/markdown"), ("csv", "text/csv"),
    ("html", "text/html"), ("htm", "text/html"), ("css", "text/css"), ("js", "text/javascript"),
    ("mjs", "text/javascript"), ("json", "application/json"), ("xml", "application/xml"),
    ("yaml", "application/yaml"), ("yml", "application/yaml"), ("sh", "application/x-shellscript"),
    ("ics", "text/calendar"), ("vcf", "text/vcard"), ("eml", "message/rfc822"),
    ("png", "image/png"), ("jpg", "image/jpeg"), ("jpeg", "image/jpeg"), ("jfif", "image/jpeg"),
    ("gif", "image/gif"), ("bmp", "image/bmp"), ("dib", "image/bmp"), ("webp", "image/webp"),
    ("svg", "image/svg+xml"), ("ico", "image/vnd.microsoft.icon"), ("tif", "image/tiff"),
    ("tiff", "image/tiff"), ("heic", "image/heic"), ("avif", "image/avif"), ("xcf", "image/x-xcf"),
    ("psd", "image/vnd.adobe.photoshop"),
    ("mp3", "audio/mpeg"), ("wav", "audio/x-wav"), ("flac", "audio/flac"), ("ogg", "audio/ogg"),
    ("oga", "audio/ogg"), ("opus", "audio/opus"), ("m4a", "audio/mp4"), ("aac", "audio/aac"),
    ("mid", "audio/midi"), ("midi", "audio/midi"),
    ("mp4", "video/mp4"), ("m4v", "video/mp4"), ("mov", "video/quicktime"), ("mkv", "video/x-matroska"),
    ("webm", "video/webm"), ("mpg", "video/mpeg"), ("mpeg", "video/mpeg"), ("avi", "video/x-msvideo"),
    ("wmv", "video/x-ms-wmv"), ("ogv", "video/ogg"), ("3gp", "video/3gpp"),
    ("pdf", "application/pdf"), ("rtf", "application/rtf"), ("epub", "application/epub+zip"),
    ("doc", "application/msword"), ("xls", "application/vnd.ms-excel"), ("ppt", "application/vnd.ms-powerpoint"),
    ("docx", "application/vnd.openxmlformats-officedocument.wordprocessingml.document"),
    ("xlsx", "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"),
    ("pptx", "application/vnd.openxmlformats-officedocument.presentationml.presentation"),
    ("odt", "application/vnd.oasis.opendocument.text"),
    ("ods", "application/vnd.oasis.opendocument.spreadsheet"),
    ("odp", "application/vnd.oasis.opendocument.presentation"),
    ("odg", "application/vnd.oasis.opendocument.graphics"),
    ("zip", "application/zip"), ("7z", "application/x-7z-compressed"), ("rar", "application/vnd.rar"),
    ("gz", "application/gzip"), ("tar", "application/x-tar"), ("xz", "application/x-xz"), ("bz2", "application/x-bzip2"),
    ("ttf", "font/ttf"), ("otf", "font/otf"), ("woff", "font/woff"), ("woff2", "font/woff2"),
    ("exe", "application/vnd.microsoft.portable-executable"), ("exe", "application/x-msdownload"),
    ("msi", "application/x-msi"), ("dmg", "application/x-apple-diskimage"),
    ("apk", "application/vnd.android.package-archive"), ("deb", "application/vnd.debian.binary-package"),
    ("deb", "application/x-debian-package"), ("rpm", "application/x-rpm"),
    ("iso", "application/x-iso9660-image"), ("torrent", "application/x-bittorrent"),
];

/// The MIME type of an ending in lower case, or an empty text.
pub fn mime_of(ending: &str) -> &'static str {
    MIMES.iter().find(|(e, _)| *e == ending).map_or("", |(_, mime)| mime)
}

/// The usual ending of a MIME type, or an empty text.
pub fn ending_of(mime: &str) -> &'static str {
    MIMES.iter().find(|(_, m)| *m == mime).map_or("", |(ending, _)| ending)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists() {
        let list = clean(" .BMP=image/bmp  .dib image/PNG * .a/b=c  image/ .x=y ümlaut/x .c++ ");
        assert_eq!(list, ".bmp=image/bmp .dib image/png * .c++");
        assert_eq!(fit(&list, "bmp", ""), Fit::Type);
        assert_eq!(fit(&list, "", "image/bmp"), Fit::Type);
        assert_eq!(fit(&list, "png", "image/png"), Fit::Type);
        assert_eq!(fit(&list, "txt", "text/plain"), Fit::Any);
        assert_eq!(fit(".bmp", "", ""), Fit::No);
        assert_eq!(fit("", "", ""), Fit::No);
        let folders = clean(".RTFD/=text/rtfd .band/ .drp ./");
        assert_eq!(folders, ".rtfd/=text/rtfd .band/ .drp");
        assert!(fits_folder(&folders, "rtfd") && fits_folder(&folders, "band"));
        assert!(!fits_folder(&folders, "drp") && !fits_folder(&folders, "") && !fits_folder("*", "band"));
        assert_eq!(fit(&folders, "band", ""), Fit::No);
        assert_eq!(endings(".a=b/c .rtfd/ image/png * .d").collect::<Vec<_>>(), ["a", "d"]);
        assert!(is_fixed("DMG") && !is_fixed("png"));
    }

    #[test]
    fn long_lists_end_with_a_whole_entry() {
        let list = clean(&"application/x-something ".repeat(5000));
        assert!(list.len() <= OPENS_MAX && list.len() > OPENS_MAX - 30 && list.ends_with("something"));
    }

    #[test]
    fn bundles() {
        let own = |path| is_bundle_in(path, "/Users/anna/Applications");
        assert!(own("/Users/anna/Applications/Müllers Spiel.app") && own("/Users/anna/Applications/Games/A.app"));
        for path in [
            "/Users/anna/Applications/../../ben/Applications/A.app",
            "/Users/anna/Applications//A.app",
            "/Users/anna/Applications/A.app/B.app",
            "/Users/anna/Applications/.app",
            "/Users/anna/Applications/A.app/",
            "/Users/anna/ApplicationsX/A.app",
            "/Users/anna/Applications",
            "/Users/anna/Applications/A\n.app",
        ] {
            assert!(!own(path), "{path}");
        }
        assert_ne!(key("/Applications/A.app"), key("/Applications/B.app"));
    }

    #[test]
    fn records_are_not_written_directly() {
        for path in ["files", "files/programs", "files/programs/0123/app"] {
            assert!(is_guarded(path) && is_guarded_namespace(path));
        }
        assert!(!is_guarded("files/defaults/ext/png") && !is_guarded("filesystem") && !is_guarded("files/programsx"));
        assert!(is_guarded_namespace("files/defaults") && !is_guarded_namespace("filesystem"));
    }

    #[test]
    fn info_values() {
        let text = "id=x\nname=Mein Programm\r\nopens = .a .b\nnames=no\nempty=\n";
        assert_eq!(info(text, "name"), Some("Mein Programm"));
        assert_eq!(info(text, "opens"), Some(".a .b"));
        assert_eq!(info(text, "empty"), None);
        assert_eq!(info(text, "nam"), None);
    }

    #[test]
    fn the_table() {
        for (ending, mime) in MIMES {
            assert!(is_ending(ending) && is_mime(mime), "{ending} {mime}");
        }
        assert_eq!((mime_of("jpeg"), ending_of("image/jpeg")), ("image/jpeg", "jpg"));
        assert_eq!(ending_of("application/x-msdownload"), "exe");
        assert_eq!((mime_of(""), ending_of("application/octet-stream")), ("", ""));
    }
}
