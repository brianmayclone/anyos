//! Credential scopes for password-authenticated file protocols.
extern crate alloc;
use alloc::string::String;

/// Identify a server independently of the selected directory.
pub fn scope(source: &str) -> Option<(&str, String, u16)> {
    let (scheme, rest) = source.split_once("://")?;
    let default_port = match scheme {
        "ftp" | "ftps" => 21,
        "ftps+implicit" => 990,
        "webdavs" => 443,
        _ => return None,
    };
    let authority = rest.split('/').next()?;
    let (host, port) = match authority.rsplit_once(':') {
        Some((host, port)) => (host, port.parse::<u16>().ok()?),
        None => (authority, default_port),
    };
    if port == 0
        || host.is_empty()
        || !host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".-_".contains(&b))
    {
        return None;
    }
    Some((scheme, host.to_ascii_lowercase(), port))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn equivalent_directory_urls_share_scope() {
        assert_eq!(scope("ftps://NAS/folder"), scope("ftps://nas:21/other"));
        assert_eq!(
            scope("webdavs://NAS/"),
            scope("webdavs://nas:443/team/docs")
        );
    }

    #[test]
    fn credentials_are_isolated_by_protocol_host_and_port() {
        let base = scope("ftps://nas");
        for url in [
            "ftp://nas",
            "ftps+implicit://nas:21",
            "ftps://other",
            "ftps://nas:22",
        ] {
            assert_ne!(base, scope(url));
        }
    }

    #[test]
    fn unsupported_or_invalid_authorities_have_no_scope() {
        for url in [
            "webdav://nas",
            "sftp://nas",
            "nfs://nas",
            "iscsi://nas",
            "ftp://user@nas",
            "ftp://nas:0",
            "ftp://:21",
            "ftp://nas:invalid",
        ] {
            assert_eq!(scope(url), None, "{url}");
        }
    }
}
