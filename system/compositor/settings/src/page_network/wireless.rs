//! Read-only presentation of the network tray's latest scan.
extern crate alloc;
use alloc::{string::String, vec::Vec};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Network {
    pub name: Vec<u8>,
    pub mode: &'static str,
    pub signal: i8,
    pub active: bool,
}

pub(crate) fn group(mut rows: Vec<Network>) -> Vec<Network> {
    rows.sort_by(|a, b| b.active.cmp(&a.active).then(b.signal.cmp(&a.signal)));
    let mut result: Vec<Network> = Vec::new();
    for row in rows {
        if row.name.is_empty()
            || result
                .iter()
                .any(|other| other.name == row.name && other.mode == row.mode)
        {
            continue;
        }
        result.push(row);
    }
    result
}

pub(crate) fn title(raw: &[u8], width: impl Fn(&str) -> u32) -> String {
    let mut title: String = String::from_utf8_lossy(raw)
        .chars()
        .map(|c| if c.is_control() { '�' } else { c })
        .collect();
    if width(&title) > 188 {
        let dots = width("…");
        while !title.is_empty() && width(&title) + dots > 188 {
            title.pop();
        }
        title.push('…');
    }
    title
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn keeps_joined_peer_and_distinct_profiles() {
        let row = |mode, signal, active| Network {
            name: b"Desk".to_vec(),
            mode,
            signal,
            active,
        };
        assert_eq!(
            group(vec![
                row("Open", -40, false),
                row("WPA2", -65, false),
                row("WPA2", -76, true),
                row("Open", i8::MIN, false)
            ]),
            vec![row("WPA2", -76, true), row("Open", -40, false)]
        );
    }
    #[test]
    fn measured_utf8_labels() {
        assert_eq!(title(b"a\n\xffb", |_| 20), "a��b");
        assert_eq!(
            title("öüäÄ".as_bytes(), |s| s.chars().count() as u32 * 60),
            "öü…"
        );
    }
}
