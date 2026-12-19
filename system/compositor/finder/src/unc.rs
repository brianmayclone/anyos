//! UNC locations and MS-DFSC storage referrals. No credentials in paths.
#[cfg(not(test))]
use anyos_std::{format, String, Vec};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Share {
    pub host: String,
    pub share: String,
    pub suffix: String,
}

pub fn network_path(path: &str) -> bool {
    path.starts_with("\\\\")
        || path.starts_with("//")
        || path
            .get(..6)
            .is_some_and(|p| p.eq_ignore_ascii_case("smb://"))
}

impl Share {
    pub fn parse(path: &str) -> Option<Self> {
        if !network_path(path) || path.len() > 512 {
            return None;
        }
        let input = path
            .get(
                if path.starts_with("//") || path.starts_with("\\\\") {
                    2
                } else {
                    6
                }..,
            )?
            .replace('\\', "/");
        let mut parts = input.trim_end_matches('/').split('/');
        let host = parts.next()?;
        if host.len() > 253
            || !host.split('.').all(|label| {
                (1..=63).contains(&label.len())
                    && !label.starts_with('-')
                    && !label.ends_with('-')
                    && label
                        .bytes()
                        .all(|c| c.is_ascii_alphanumeric() || c == b'-')
            })
        {
            return None;
        }
        let valid = |part: &str| {
            !part.is_empty()
                && part.len() <= 255
                && !part.ends_with(['.', ' '])
                && !part.starts_with(' ')
                && !part.contains([':', '*', '?', '"', '<', '>', '|'])
                && !part.chars().any(|c| {
                    c.is_control() || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
                })
        };
        let share = parts.next()?;
        if !valid(share) || share.eq_ignore_ascii_case("IPC$") {
            return None;
        }
        let mut suffix = String::new();
        for p in parts {
            if !valid(p) {
                return None;
            }
            suffix.push('/');
            suffix.push_str(p);
        }
        Some(Self {
            host: host.to_ascii_lowercase(),
            share: String::from(share),
            suffix,
        })
    }

    pub fn request(&self) -> String {
        format!(
            "\\{}\\{}{}",
            self.host,
            self.share,
            self.suffix.replace('/', "\\")
        )
    }

    // Only storage referrals. Do not follow domain name lists, alternate
    // paths or nested referrals silently. The UI confirms each destination.
    pub fn referrals(&self, buf: &[u8]) -> Option<Vec<Self>> {
        let word =
            |i: usize| Some(u16::from_le_bytes(buf.get(i..i + 2)?.try_into().ok()?) as usize);
        let consumed = word(0)?;
        let count = word(2)?;
        if consumed % 2 != 0 || !(1..=32).contains(&count) || word(4)? & 2 == 0 {
            return None;
        }
        let request = self.request();
        let units: Vec<_> = request.encode_utf16().collect();
        let suffix = String::from_utf16(units.get(consumed / 2..)?).ok()?;
        let root = format!("\\{}\\{}", self.host, self.share);
        if consumed < root.encode_utf16().count() * 2
            || !(suffix.is_empty() || suffix.starts_with('\\'))
        {
            return None;
        }
        let mut positions = Vec::new();
        let mut i = 8;
        for _ in 0..count {
            let version = word(i)?;
            let size = word(i + 2)?;
            if !matches!(version, 3 | 4) || size < 18 || size % 2 != 0 || word(i + 6)? & 2 != 0 {
                return None;
            }
            let offset = word(i + 16)?;
            if offset % 2 != 0 {
                return None;
            }
            positions.push(i + offset);
            i += size;
            if i > buf.len() {
                return None;
            }
        }
        let mut targets = Vec::new();
        for offset in positions {
            if offset < i {
                return None;
            }
            let mut j = offset;
            let mut units = Vec::new();
            loop {
                let c = word(j)?;
                if c == 0 {
                    break;
                }
                if units.len() >= 512 {
                    return None;
                }
                units.push(c as u16);
                j += 2;
            }
            let target = String::from_utf16(&units).ok()?;
            if !target.starts_with('\\') {
                return None;
            }
            let unc = format!(
                "\\\\{}{}",
                target.trim_start_matches('\\').trim_end_matches('\\'),
                suffix
            );
            let resolved = Self::parse(&unc)?;
            if !resolved.request().eq_ignore_ascii_case(&request) && !targets.contains(&resolved) {
                targets.push(resolved);
            }
        }
        Some(targets)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_ambiguous_names_and_path_escape() {
        for p in [
            r"\\server",
            r"\\user:secret@host\share",
            r"\\?\UNC\server\share",
            r"\\host\share\..\dir",
            r"\\host\share\\dir",
            "smb://host/share/a\nb",
            "//foo/IPC$",
            "//host/share/file:stream",
            "//host./a",
        ] {
            assert_eq!(Share::parse(p), None, "{p}");
        }
        assert!(!network_path("/Users/me"));
    }
    #[test]
    fn unc_and_smb_map_identically() {
        let a = Share::parse(r"\\FS-01\Team Data\Grüße\").unwrap();
        assert_eq!(a, Share::parse("smb://fs-01/Team Data/Grüße").unwrap());
        assert_eq!(a.request(), r"\fs-01\Team Data\Grüße");
    }
    #[test]
    fn preserve_unicode_suffix_and_reject_truncation() {
        let q = Share::parse(r"\\example.org\büro\📁\a\b").unwrap();
        let consumed = r"\example.org\büro\📁".encode_utf16().count() * 2;
        let mut b = vec![consumed as u8, 0, 1, 0, 2, 0, 0, 0, 3, 0, 34, 0, 0, 0, 0, 0];
        b.resize(42, 0);
        b[24] = 34;
        b.extend(
            "\\fs\\share\\資料\0"
                .encode_utf16()
                .flat_map(u16::to_le_bytes),
        );
        assert_eq!(
            q.referrals(&b).unwrap(),
            [Share::parse(r"\\fs\share\資料\a\b").unwrap()]
        );
        for i in 0..b.len() {
            assert!(q.referrals(&b[..i]).is_none());
        }
        b[0] -= 2;
        assert!(q.referrals(&b).is_none());
        b[0] += 2;
        b[24] = 4;
        assert!(q.referrals(&b).is_none());
    }
}
