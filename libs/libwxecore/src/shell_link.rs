//! Windows shortcuts, see MS-SHLLINK. The ShellLink class in
//! `win32/shell_link.c` writes the same format.
use alloc::{string::String, vec::Vec};

const CLASS: [u8; 16] = [1, 0x14, 2, 0, 0, 0, 0, 0, 0xc0, 0, 0, 0, 0, 0, 0, 0x46];

#[derive(Default)]
pub struct Link {
    pub target: String,
    pub description: String,
    pub arguments: String,
    pub folder: String,
    pub icon: String,
    pub index: i32,
    pub show: u32,
    pub hotkey: u16,
}

pub(crate) fn encode(link: &Link) -> Option<Vec<u8>> {
    // The ANSI path of LinkInfo is mandatory. All paths here are ASCII.
    if !link.target.is_ascii() || link.target.len() >= 260 {
        return None;
    }
    let texts = [
        (0x4, link.description.as_str()),
        (0x10, link.folder.as_str()),
        (0x20, link.arguments.as_str()),
        (0x40, link.icon.as_str()),
    ];
    let mut flags = 0x2u32 | 0x80; // LinkInfo, Unicode strings
    for (bit, text) in texts {
        if !text.is_empty() {
            flags |= bit;
        }
    }
    let mut out = Vec::new();
    out.extend_from_slice(&0x4cu32.to_le_bytes());
    out.extend_from_slice(&CLASS);
    out.extend_from_slice(&flags.to_le_bytes());
    out.extend_from_slice(&0x20u32.to_le_bytes());
    out.extend_from_slice(&[0; 28]); // times and size of the target are optional
    out.extend_from_slice(&link.index.to_le_bytes());
    out.extend_from_slice(&link.show.to_le_bytes());
    out.extend_from_slice(&link.hotkey.to_le_bytes());
    out.extend_from_slice(&[0; 10]);
    // VolumeID: fixed drive without a serial number or label.
    let volume = [17u32, 3, 0, 16].map(u32::to_le_bytes).concat();
    let path = 28 + volume.len() + 1;
    let suffix = path + link.target.len() + 1;
    for field in [suffix + 1, 28, 1, 28, path, 0, suffix] {
        out.extend_from_slice(&(field as u32).to_le_bytes());
    }
    out.extend_from_slice(&volume);
    out.push(0);
    out.extend_from_slice(link.target.as_bytes());
    out.extend_from_slice(&[0, 0]);
    for (_, text) in texts.into_iter().filter(|(_, text)| !text.is_empty()) {
        let units: Vec<u16> = text.encode_utf16().collect();
        out.extend_from_slice(&u16::try_from(units.len()).ok()?.to_le_bytes());
        out.extend(units.iter().flat_map(|unit| unit.to_le_bytes()));
    }
    out.extend_from_slice(&[0; 4]);
    Some(out)
}

/// Reads a shortcut to a file on a local drive. Everything that does not lead
/// to one, or that is damaged, gives `None`.
pub fn decode(data: &[u8]) -> Option<Link> {
    let short = |at: usize| Some(u16::from_le_bytes(data.get(at..at.checked_add(2)?)?.try_into().ok()?));
    let long = |at: usize| Some(u32::from_le_bytes(data.get(at..at.checked_add(4)?)?.try_into().ok()?));
    if long(0)? != 0x4c || data.get(4..20)? != CLASS {
        return None;
    }
    let flags = long(0x14)?;
    let mut link = Link {
        index: long(0x38)? as i32,
        show: long(0x3c)?,
        hotkey: short(0x40)?,
        ..Link::default()
    };
    let mut at = 0x4c;
    if flags & 1 != 0 {
        at += 2 + short(at)? as usize; // LinkTargetIDList
    }
    if flags & 2 == 0 {
        return None;
    }
    let info = data.get(at..at.checked_add(long(at)? as usize)?)?;
    let field = |at: usize| Some(u32::from_le_bytes(info.get(at..at + 4)?.try_into().ok()?) as usize);
    if field(8)? & 1 == 0 {
        return None; // on a network share
    }
    // Paths with other characters come a second time in Unicode.
    link.target = if field(4)? >= 0x24 {
        wide(info.get(field(28)?..)?)? + &wide(info.get(field(32)?..)?)?
    } else {
        ansi(info.get(field(16)?..)?)? + &ansi(info.get(field(24)?..)?)?
    };
    at += info.len();
    let mut skipped = String::new();
    for (bit, text) in [
        (0x4, &mut link.description),
        (0x8, &mut skipped), // relative path
        (0x10, &mut link.folder),
        (0x20, &mut link.arguments),
        (0x40, &mut link.icon),
    ] {
        if flags & bit == 0 {
            continue;
        }
        let units = short(at)? as usize;
        at += 2;
        if flags & 0x80 != 0 {
            let bytes = data.get(at..at + 2 * units)?;
            *text = String::from_utf16_lossy(&words(bytes).collect::<Vec<_>>());
            at += 2 * units;
        } else {
            *text = data.get(at..at + units)?.iter().map(|b| char::from(*b)).collect();
            at += units;
        }
    }
    Some(link)
}

fn words(bytes: &[u8]) -> impl Iterator<Item = u16> + '_ {
    bytes.chunks_exact(2).map(|w| u16::from_le_bytes([w[0], w[1]]))
}

fn wide(bytes: &[u8]) -> Option<String> {
    let units: Vec<u16> = words(bytes).take_while(|unit| *unit != 0).collect();
    (2 * units.len() + 2 <= bytes.len()).then(|| String::from_utf16_lossy(&units))
}

fn ansi(bytes: &[u8]) -> Option<String> {
    let end = bytes.iter().position(|b| *b == 0)?;
    Some(bytes[..end].iter().map(|b| char::from(*b)).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_link_describes_target_folder_and_icon() {
        let link = Link {
            target: r"C:\Demo\App.exe".into(),
            folder: r"C:\Demo\".into(),
            icon: r"C:\Demo\App.ico".into(),
            index: -3,
            show: 1,
            ..Link::default()
        };
        let data = encode(&link).unwrap();
        let long = |at: usize| u32::from_le_bytes(data[at..at + 4].try_into().unwrap()) as usize;
        assert_eq!((long(0), long(0x14), long(0x3c)), (0x4c, 0xd2, 1));
        assert_eq!(long(0x38) as i32, -3);
        let info = 0x4c;
        let path = info + long(info + 16);
        assert!(data[path..].starts_with(b"C:\\Demo\\App.exe\0"));
        assert_eq!(data[info + long(info + 24)], 0);
        let strings = info + long(info);
        assert_eq!(data[strings..strings + 4], [8, 0, b'C', 0]);
        assert!(data.ends_with(&[b'o', 0, 0, 0, 0, 0]));
        assert!(encode(&Link { target: "C:\\\u{e4}".into(), ..Link::default() }).is_none());
    }

    #[test]
    fn a_link_is_read_back() {
        let link = Link {
            target: r"C:\Demo\App.exe".into(),
            description: "Größe".into(),
            arguments: "/new \"a b\"".into(),
            icon: r"C:\Demo\App.dll".into(),
            index: 7,
            show: 3,
            ..Link::default()
        };
        let data = encode(&link).unwrap();
        let got = decode(&data).unwrap();
        assert_eq!((got.target, got.description, got.arguments), (link.target, link.description, link.arguments));
        assert_eq!((got.folder.as_str(), got.icon, got.index, got.show), ("", link.icon, 7, 3));
        for at in 0..data.len() {
            let _ = decode(&data[..at]);
            let mut bad = data.clone();
            bad[at] = 0xff;
            let _ = decode(&bad);
        }
    }

    #[test]
    fn a_unicode_path_wins_over_its_ansi_form() {
        let mut data = encode(&Link { target: "C:\\x".into(), ..Link::default() }).unwrap();
        let target: Vec<u8> = "C:\\ä.exe\0".encode_utf16().flat_map(u16::to_le_bytes).collect();
        let mut info = Vec::new();
        for field in [0x24 + 1 + target.len() + 2, 0x24, 1, 0, 0x24, 0, 0x24, 0x25, 0x25 + target.len()] {
            info.extend_from_slice(&(field as u32).to_le_bytes());
        }
        info.push(0);
        info.extend_from_slice(&target);
        info.extend_from_slice(&[0, 0]);
        data.truncate(0x4c);
        data.extend_from_slice(&info);
        assert_eq!(decode(&data).unwrap().target, "C:\\ä.exe");
    }
}
