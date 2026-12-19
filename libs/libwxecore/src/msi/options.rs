//! Public MSI command-line properties. No shell expansion, filesystem
//! interpretation or environment interpolation is performed here.
use alloc::{collections::BTreeMap, string::String};

#[derive(Default)]
pub(super) struct Options {
    pub values: BTreeMap<String, String>,
    pub search: Option<super::appsearch::Search>,
    pub registry: bool,
}

impl Options {
    pub fn parse(line: &str) -> Result<Self, u32> {
        let mut result = Self::default();
        if line.len() > 32768 || line.chars().any(|c| c.is_control() && c != '\t') {
            return Err(1639);
        }
        let mut chars = line.chars().peekable();
        while chars.peek().is_some() {
            while matches!(chars.peek(), Some(' ' | '\t')) {
                chars.next();
            }
            if chars.peek().is_none() {
                break;
            }
            let mut key = String::new();
            while let Some(&c) = chars.peek() {
                if c == '=' || c == ' ' || c == '\t' {
                    break;
                }
                if key.len() == 128
                    || !(c.is_ascii_uppercase()
                        || c == '_'
                        || (!key.is_empty() && (c.is_ascii_digit() || c == '.')))
                {
                    return Err(1639);
                }
                key.push(c);
                chars.next();
            }
            while matches!(chars.peek(), Some(' ' | '\t')) {
                chars.next();
            }
            if key.is_empty() || chars.next() != Some('=') {
                return Err(1639);
            }
            while matches!(chars.peek(), Some(' ' | '\t')) {
                chars.next();
            }
            let mut value = String::new();
            let mut quoted = false;
            while let Some(c) = chars.next() {
                match c {
                    ' ' | '\t' if !quoted => break,
                    '"' if quoted && chars.peek() == Some(&'"') => {
                        chars.next();
                        value.push('"');
                    }
                    '"' => quoted = !quoted,
                    _ => value.push(c),
                }
            }
            if quoted || result.values.len() >= 128 {
                return Err(1639);
            }
            result.values.insert(key, value);
        }
        Ok(result)
    }

    pub fn get(&self, key: &str) -> Option<&str> {
        self.values.get(key).map(|s| s.as_str())
    }

    /// Keep execution narrower than inspection. The current file engine
    /// cannot repair an existing installation or override target directories.
    pub fn validate_install(&self, remove: bool) -> Result<(), u32> {
        for (key, value) in &self.values {
            let valid = match key.as_str() {
                "REBOOT" => matches!(value.as_bytes().first(), Some(b'R' | b'r' | b'S' | b's')),
                "MSIRESTARTMANAGERCONTROL" => {
                    value.eq_ignore_ascii_case("Disable")
                        || value.eq_ignore_ascii_case("DisableShutdown")
                }
                "MSIFASTINSTALL" => value.parse::<u32>().is_ok_and(|v| v <= 7),
                "REINSTALLMODE" => {
                    !value.is_empty()
                        && value
                            .bytes()
                            .all(|v| b"poedcaumsv".contains(&v.to_ascii_lowercase()))
                }
                "ADDLOCAL" if !remove => {
                    !value.is_empty() && value.split(',').all(super::sequence::identifier)
                }
                "INSTALLLEVEL" if !remove => {
                    value.parse::<u16>().is_ok_and(|n| (1..=32767).contains(&n))
                }
                "REMOVE" if remove => value.eq_ignore_ascii_case("ALL"),
                "REINSTALL" => return Err(50),
                "TRANSFORMS" | "PATCH" | "TARGETDIR" | "INSTALLDIR" | "ROOTDRIVE" | "ALLUSERS"
                | "ADDSOURCE" | "ADVERTISE" | "ADDDEFAULT" | "COMPADDLOCAL" | "COMPADDSOURCE" => {
                    false
                }
                // Boolean public flags can participate in costing. Never
                // interpret them as target paths, actions or launch commands.
                _ => matches!(value.as_str(), "0" | "1"),
            };
            if !valid {
                return Err(1639);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn public_assignments() {
        let o = Options::parse(r#"A="a ""quoted"" value" ADDLOCAL="Main,Extra" EMPTY="" A2=7"#)
            .unwrap();
        assert_eq!(o.get("EMPTY"), Some(""));
        assert_eq!(o.get("A"), Some("a \"quoted\" value"));
        assert_eq!(o.get("ADDLOCAL"), Some("Main,Extra"));
        assert!(o.validate_install(false).is_err());
        let o = Options::parse(concat!(
            "PUBLIC_FLAG=1 REBOOT=ReallySuppress MSIRESTARTMANAGERCONTROL=Disable ",
            "MSIFASTINSTALL=7 ADDLOCAL=Main REINSTALLMODE=o"
        ))
        .unwrap();
        assert_eq!(o.validate_install(false), Ok(()));
        assert_eq!(o.validate_install(true), Err(1639));
        for line in ["=a", "1FOO=x", "NotPublic=yes", "A=\"unclosed", "B=1\nX"] {
            assert!(Options::parse(line).is_err());
        }
    }
}
