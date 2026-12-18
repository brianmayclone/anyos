// SPDX-License-Identifier: MIT
/// Scope every message to a local account and the canonical inbox.
/// Reject aliases, non-canonical numbers and any user-supplied path.
pub fn parse(input: &str) -> Option<(&str, u32)> {
    let (account, number) = input.split_once(":INBOX:")?;
    if account.len() != 8
        || !account.bytes().all(|c| c.is_ascii_hexdigit())
        || number.starts_with('0')
        || !number.bytes().all(|c| c.is_ascii_digit())
    {
        return None;
    }
    Some((account, number.parse().ok()?))
}

#[cfg(test)]
mod tests {
    #[test]
    fn priority_is_header_only() {
        for line in [
            "Importance: High",
            "priority: urgent",
            "X-Priority: 1 (Highest)",
            "X-Priority: 2",
        ] {
            assert!(super::urgent(line));
        }
        assert!(!super::urgent("Subject: Hi\r\n\r\nImportance: High"));
        assert!(!super::urgent("X-Priority: 10"));
    }
    #[test]
    fn only_canonical_keys() {
        assert_eq!(super::parse("a0b0c0d0:INBOX:42"), Some(("a0b0c0d0", 42)));
        for key in [
            "../:INBOX:1",
            "a0b0c0d0:Sent:42",
            "a0b0c0d0:INBOX:01",
            "a0b0c0d0:INBOX:0",
            "a0b0c0d0:INBOX:4294967296",
            "a0b0c0d0:INBOX:1 --help",
        ] {
            assert!(super::parse(key).is_none());
        }
    }
}

#[allow(dead_code)]
pub fn urgent(raw: &str) -> bool {
    raw.lines().take_while(|line| !line.is_empty()).any(|line| {
        let Some((name, value)) = line.split_once(':') else {
            return false;
        };
        let value = value.trim();
        (name.eq_ignore_ascii_case("Importance") && value.eq_ignore_ascii_case("high"))
            || (name.eq_ignore_ascii_case("Priority") && value.eq_ignore_ascii_case("urgent"))
            || (name.eq_ignore_ascii_case("X-Priority")
                && matches!(value.split_whitespace().next(), Some("1" | "2")))
    })
}
