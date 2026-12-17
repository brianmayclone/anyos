//! The Debian archive carries individual trust anchors. Its postinst would
//! normally select the Mozilla set and invoke update-ca-certificates.
//! Only bootstrap an absent bundle. Leave local policy and replacements alone.
const PREFIX: &str = "usr/share/ca-certificates/";

fn anchor<'a>(line: &'a str, config: Option<&str>) -> Option<&'a str> {
    let path = line
        .strip_prefix("Path: ")
        .or_else(|| line.strip_prefix('/'))?;
    let name = path.strip_prefix(PREFIX)?;
    let file = name.strip_prefix("mozilla/")?;
    if !file.ends_with(".crt")
        || file.starts_with('.')
        || file.contains(['/', '\\'])
        || file.chars().any(char::is_control)
    {
        return None;
    }
    if let Some(config) = config {
        let mut selected = false;
        for rule in config.lines().map(str::trim) {
            if rule.strip_prefix('!') == Some(name) {
                return None;
            }
            selected |= rule == name;
        }
        if !selected {
            return None;
        }
    }
    Some(path)
}

#[cfg(not(test))]
pub(crate) fn bootstrap(rootfs: &str, manifest: &str) -> bool {
    use super::*;
    let bundle = linux_path_in_rootfs(rootfs, "/etc/ssl/certs/ca-certificates.crt");
    if path_exists_no_follow(&bundle) {
        return true;
    }
    let plain = |path: &str| resolve_rootfs_symlink_path(rootfs, path).as_deref() == Some(path);
    if !plain(&bundle) {
        return false;
    }
    let policy = linux_path_in_rootfs(rootfs, "/etc/ca-certificates.conf");
    let config = if path_exists_no_follow(&policy) {
        if !plain(&policy) {
            return false;
        }
        let Ok(text) = fs::read_to_string(&policy) else {
            return false;
        };
        Some(text)
    } else {
        None
    };

    let mut pem = Vec::new();
    for rel in manifest
        .lines()
        .filter_map(|s| anchor(s, config.as_deref()))
    {
        let path = linux_path_in_rootfs(rootfs, rel);
        if !plain(&path) || !(1..=64 * 1024).contains(&file_size(&path)) {
            return false;
        }
        let Ok(data) = fs::read_to_string(&path) else {
            return false;
        };
        let cert = data.trim();
        let Some(body) = cert
            .strip_prefix("-----BEGIN CERTIFICATE-----")
            .and_then(|s| s.strip_suffix("-----END CERTIFICATE-----"))
        else {
            return false;
        };
        if body.trim().is_empty()
            || !body.bytes().all(|c| {
                c.is_ascii_alphanumeric() || c.is_ascii_whitespace() || b"+/=".contains(&c)
            })
        {
            return false;
        }
        pem.extend_from_slice(cert.as_bytes());
        pem.push(b'\n');
    }
    if pem.is_empty() {
        return config.is_some();
    }
    write_bytes_atomic(&bundle, &pem)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_distro_manifest_entries() {
        let path = "usr/share/ca-certificates/mozilla/Root.crt";
        assert_eq!(
            anchor("Path: usr/share/ca-certificates/mozilla/Root.crt", None),
            Some(path)
        );
        assert_eq!(
            anchor("/usr/share/ca-certificates/mozilla/Root.crt", None),
            Some(path)
        );
        assert!(anchor("/usr/share/ca-certificates/mozilla/../local.crt", None).is_none());
        assert!(anchor("/usr/share/doc/ca-certificates/examples/local.crt", None).is_none());
    }
    #[test]
    fn explicit_choices_and_exclusions() {
        let line = "/usr/share/ca-certificates/mozilla/Root.crt";
        assert!(anchor(line, Some("mozilla/Root.crt\n")).is_some());
        assert!(anchor(line, Some("")).is_none());
        assert!(anchor(line, Some("# mozilla/Root.crt")).is_none());
        assert!(anchor(line, Some("mozilla/Root.crt\n!mozilla/Root.crt\n")).is_none());
    }
}
