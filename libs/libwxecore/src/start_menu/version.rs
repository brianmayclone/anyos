//! Update only the version field of a launcher made for this exact shortcut.
use alloc::{format, string::String};

pub(super) fn launcher_id(link: &str) -> String {
    format!("org.wxe.{}", link.replace(|c: char| !c.is_ascii_alphanumeric(), "-"))
}

pub(super) fn revised(info: &str, link: &str, version: &str) -> Option<String> {
    let field = |key: &str| {
        let mut values = info.lines().filter(|line| {
            line.split_once('=').is_some_and(|(name, _)| name.trim() == key)
        });
        let value = values.next()?.strip_prefix(key)?.strip_prefix('=')?;
        values.next().is_none().then_some(value)
    };
    if field("id")? != launcher_id(link) || field("exec")? != "Launch" || field("wxe_link")? != link {
        return None;
    }
    let old = field("version")?;
    let marked = match field("version_source") {
        Some("ProductVersion") => true,
        Some(_) => return None,
        None if info.lines().any(|line| {
            line.split_once('=').is_some_and(|(key, _)| key.trim() == "version_source")
        }) => return None,
        None => false,
    };
    if old == version && marked {
        return None;
    }
    // Preserve all other bytes, including CRLF and a missing final newline.
    let mut result = String::new();
    for line in info.split_inclusive('\n') {
        if let Some(value) = line.strip_prefix("version=") {
            if !marked {
                result.push_str("version_source=ProductVersion");
                result.push_str(if line.ends_with("\r\n") { "\r\n" } else { "\n" });
            }
            result.push_str("version=");
            result.push_str(version);
            result.push_str(value.strip_prefix(old)?);
        } else {
            result.push_str(line);
        }
    }
    Some(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    const INFO: &str = "id=org.wxe.Tools-A-lnk\r\nexec=Launch\r\nversion=1.0\r\nwxe_link=Tools/A.lnk\r\nnotes=version=1.0";

    #[test]
    fn only_the_generated_version_changes() {
        let new = revised(INFO, "Tools/A.lnk", "0.85").unwrap();
        assert_eq!(new, INFO.replacen("version=1.0", "version_source=ProductVersion\r\nversion=0.85", 1));
        assert_eq!(revised(&new, "Tools/A.lnk", "0.85"), None);
    }

    #[test]
    fn replacing_the_program_can_clear_an_old_version() {
        let new = revised(INFO, "Tools/A.lnk", "").unwrap();
        assert!(new.contains("version=\r\nwxe_link="));
        assert_eq!(revised(&new, "Tools/A.lnk", ""), None);
    }

    #[test]
    fn real_one_point_zero_is_distinguishable_from_the_old_placeholder() {
        let new = revised(INFO, "Tools/A.lnk", "1.0").unwrap();
        assert!(new.contains("version_source=ProductVersion\r\nversion=1.0\r\n"));
        assert_eq!(revised(&new, "Tools/A.lnk", "1.0"), None);
    }

    #[test]
    fn unrelated_or_ambiguous_metadata_is_left_alone() {
        assert_eq!(revised(INFO, "Tools/B.lnk", "2"), None);
        for info in [
            INFO.replace("org.wxe.", "org.other."),
            INFO.replace("exec=Launch", "exec=Custom"),
            INFO.replace("version=1.0\r\n", ""),
            format!("{INFO}\nversion_source=other"),
            format!("{INFO}\nversion_source=ProductVersion\nversion_source=other"),
            format!("{INFO}\nversion=3"),
            format!("{INFO}\n version = 3"),
            format!("{INFO}\nwxe_link=Tools/A.lnk"),
        ] {
            assert_eq!(revised(&info, "Tools/A.lnk", "2"), None);
        }
    }
}
