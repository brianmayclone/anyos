//! The packed Android that installers and updates carry, see
//! `scripts/pack_android.py`. Everything here is checked before it is used.
use alloc::{format, string::String, vec::Vec};

/// Where the archives lie. Updates may replace this folder.
pub const PACKED: &str = "/System/share/axe";
pub const LIST: &str = "/System/share/axe/android.list";
/// Where Android is unpacked: LXE runs programs only from its own root folder.
pub const HOME: &str = "/System/var/lxe/rootfs/opt/axe";
/// In `HOME`: which Android this is, written last.
pub const VERSION: &str = "version";
/// Progress for apps that wait, see `State`.
pub const STATE: &str = "/System/var/lxe/rootfs/opt/axe.state";

const MAGIC: &str = "ANYOS-ANDROID-1 ";
/// Limits against damaged lists
const PARTS: usize = 256;
const BYTES: u64 = 4 << 30;

#[derive(Debug, PartialEq)]
pub struct Part<'a> {
    pub digest: [u8; 32],
    pub packed: u64,
    pub bytes: u64,
    pub entries: u32,
    pub name: &'a str,
}

#[derive(Debug, PartialEq)]
pub struct List<'a> {
    /// Names this Android: the checksum of the lines below it.
    pub id: &'a str,
    pub parts: Vec<Part<'a>>,
}

fn hex(text: &str) -> Option<[u8; 32]> {
    let mut out = [0; 32];
    if text.len() != 64 || !text.bytes().all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c)) {
        return None;
    }
    for (i, byte) in out.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&text[2 * i..2 * i + 2], 16).ok()?;
    }
    Some(out)
}

/// Only the name of the Android that a list describes, or that a version file holds.
pub fn id(list: &str) -> Option<&str> {
    let id = list.lines().next()?.strip_prefix(MAGIC)?;
    hex(id).map(|_| id)
}

/// `sum` calculates SHA-256.
pub fn parse<'a>(list: &'a str, sum: impl Fn(&[u8]) -> [u8; 32]) -> Option<List<'a>> {
    let id = id(list)?;
    let body = &list[MAGIC.len() + id.len()..];
    let body = body.strip_prefix('\n')?;
    if Some(sum(body.as_bytes())) != hex(id) {
        return None;
    }
    let mut parts: Vec<Part> = Vec::new();
    for line in body.lines() {
        let mut words = line.split(' ');
        let part = Part {
            digest: hex(words.next()?)?,
            packed: words.next()?.parse().ok()?,
            bytes: words.next()?.parse().ok()?,
            entries: words.next()?.parse().ok()?,
            name: words.next()?,
        };
        let plain = part.name.starts_with("android-")
            && part.name.bytes().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'.'));
        if words.next().is_some() || !plain || parts.len() == PARTS || part.packed > BYTES || part.bytes > BYTES {
            return None;
        }
        parts.push(part);
    }
    let bytes: u64 = parts.iter().map(|p| p.bytes).sum();
    (!parts.is_empty() && bytes <= BYTES).then_some(List { id, parts })
}

impl List<'_> {
    pub fn bytes(&self) -> u64 {
        self.parts.iter().map(|p| p.bytes).sum()
    }
    /// Room on the disk: files occupy whole clusters.
    pub fn room(&self) -> u64 {
        self.bytes() + self.parts.iter().map(|p| p.entries as u64).sum::<u64>() * 32768 + (64 << 20)
    }
}

/// Whether an archive may create this path below the target folder.
pub fn plain_path(path: &str) -> bool {
    !path.is_empty()
        && path.len() <= 200
        && path.bytes().all(|c| (32..127).contains(&c) && c != b'\\' && c != b':')
        && path.split('/').all(|p| !p.is_empty() && p != "." && p != ".." && !p.ends_with(['.', ' ']))
}

/// Whether a link at `path` stays below the target folder.
pub fn inner_link(path: &str, target: &str) -> bool {
    if target.is_empty() || target.starts_with('/') || target.bytes().any(|c| !(32..127).contains(&c)) {
        return false;
    }
    let mut depth = path.split('/').count() - 1;
    for part in target.split('/') {
        match part {
            "" | "." => {}
            ".." if depth == 0 => return false,
            ".." => depth -= 1,
            _ => depth += 1,
        }
    }
    true
}

#[derive(Debug, PartialEq, Clone, Copy)]
pub enum State {
    /// Percent
    Unpacking(u32),
    /// Everything is unpacked, but apps still use the version before.
    Waiting,
    /// So many MB are missing on the disk.
    NoRoom(u32),
    Failed,
}

impl State {
    pub fn text(self) -> String {
        match self {
            State::Unpacking(n) => format!("unpacking {n}"),
            State::Waiting => "waiting 0".into(),
            State::NoRoom(n) => format!("room {n}"),
            State::Failed => "failed 0".into(),
        }
    }
    pub fn parse(text: &str) -> Option<State> {
        let (word, number) = text.trim().split_once(' ')?;
        let number = number.parse().ok()?;
        match word {
            "unpacking" if number <= 100 => Some(State::Unpacking(number)),
            "waiting" => Some(State::Waiting),
            "room" => Some(State::NoRoom(number)),
            "failed" => Some(State::Failed),
            _ => None,
        }
    }
}

#[derive(Debug, PartialEq, Clone, Copy)]
pub enum Presence {
    Ready,
    /// Has to be unpacked first.
    Packed,
    Missing,
}

/// `list` is what came with the system, `version` what was unpacked. A tree
/// without either was put there by a build for tests.
pub fn presence(list: Option<&str>, version: Option<&str>, launcher: bool) -> Presence {
    match list.map(id) {
        None if launcher => Presence::Ready,
        None | Some(None) => Presence::Missing,
        Some(wanted) if launcher && version.and_then(id) == wanted => Presence::Ready,
        _ => Presence::Packed,
    }
}

/// Apply the same check to the installed runtime and its staged replacement.
#[cfg(target_os = "none")]
pub fn has_launcher(folder: &str) -> bool {
    let mut info = [0; 7];
    anyos_std::fs::lstat(&format!("{folder}/enter"), &mut info) == 0
        && info[0] == 0
        && info[1] != 0
        && info[2] & 1 == 0
}

#[cfg(target_os = "none")]
pub fn installed() -> Presence {
    use anyos_std::fs;
    let text = |path: &str| fs::read_to_string(path).ok();
    presence(text(LIST).as_deref(), text(&format!("{HOME}/{VERSION}")).as_deref(), has_launcher(HOME))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sum(data: &[u8]) -> [u8; 32] {
        [data.len() as u8; 32]
    }
    fn list(body: &str) -> String {
        format!("{MAGIC}{}\n{body}", format!("{:02x}", body.len() as u8).repeat(32))
    }
    #[test]
    fn a_list_must_match_its_checksum() {
        let line = format!("{} 10 20 3 android-00.tar.xz\n", "ab".repeat(32));
        let good = list(&line);
        let parsed = parse(&good, sum).unwrap();
        assert_eq!((parsed.parts.len(), parsed.bytes(), parsed.parts[0].digest[0]), (1, 20, 0xab));
        assert!(parsed.room() > 20);
        assert_eq!(parse(&format!("{good}{line}"), sum), None);
        for bad in ["../x", "android-../x", "android-00.tar.xz x", "/etc/x"] {
            assert_eq!(parse(&list(&line.replace("android-00.tar.xz", bad)), sum), None, "{bad}");
        }
        for bad in ["", "ANYOS-ANDROID-1", "ANYOS-ANDROID-2 00\n", &list("")] {
            assert_eq!(parse(bad, sum), None);
        }
        assert_eq!(parse(&list(&line.replace(" 20 ", " 99999999999999 ")), sum), None);
    }
    #[test]
    fn archives_stay_in_their_folder() {
        for good in ["enter", "tree/system/bin/linker64", "tree/apex/com.android.art@1/lib64/a+b.so"] {
            assert!(plain_path(good), "{good}");
        }
        for bad in ["", "/etc/passwd", "../x", "tree/../../x", "tree//x", "tree/./x", "tree/x/", "a:b", "a\\b", "ä", "x/.. /y", "x."] {
            assert!(!plain_path(bad), "{bad}");
        }
        assert!(inner_link("tree/apex/a/lib64/libc.so", "../../../system/lib64/libc.so"));
        assert!(inner_link("tree/a", "b"));
        for (path, target) in [("tree/a", "/etc/passwd"), ("tree/a", "../../etc"), ("a", ".."), ("a", ""), ("tree/a", "../b/../../c")] {
            assert!(!inner_link(path, target), "{path} {target}");
        }
    }
    #[test]
    fn an_old_android_is_not_used_after_an_update() {
        let (new, old) = (list("a"), list("ab"));
        assert_eq!(presence(Some(&new), Some(&new), true), Presence::Ready);
        assert_eq!(presence(Some(&new), Some(&old), true), Presence::Packed);
        assert_eq!(presence(Some(&new), None, true), Presence::Packed);
        assert_eq!(presence(Some(&new), Some(&new), false), Presence::Packed);
        assert_eq!(presence(None, None, true), Presence::Ready);
        assert_eq!(presence(None, None, false), Presence::Missing);
        assert_eq!(presence(Some("damaged"), None, true), Presence::Missing);
    }
    #[test]
    fn states_survive_the_file() {
        for state in [State::Unpacking(42), State::NoRoom(700), State::Failed] {
            assert_eq!(State::parse(&state.text()), Some(state));
        }
        assert_eq!(State::parse("unpacking 101"), None);
        assert_eq!(State::parse(""), None);
    }
}
