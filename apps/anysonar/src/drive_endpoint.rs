//! Server address and service port for discovered file/storage endpoints.
extern crate alloc;

use alloc::string::String;
use core::net::IpAddr;

pub struct Endpoint {
    pub ip: Option<IpAddr>,
    pub name: String,
    pub port: Option<u16>,
}

/// Parse the authority only; colons in directory paths and target names are
/// unrelated to the service port.
pub fn parse(source: &str) -> Endpoint {
    let mut endpoint = Endpoint { ip: None, name: String::new(), port: None };
    let (rest, default_port) = if let Some(rest) = source.strip_prefix("//") {
        (rest, 445)
    } else {
        let Some((scheme, rest)) = source.split_once("://") else { return endpoint; };
        let port = match scheme {
            "smb" => 445,
            "nfs" => 2049,
            "ftp" | "ftps" => 21,
            "ftps+implicit" => 990,
            "ssh" | "sftp" => 22,
            "webdav" => 80,
            "webdavs" => 443,
            "iscsi" => 3260,
            "nvme+tcp" => 8009,
            "afp" => 548,
            _ => return endpoint,
        };
        (rest, port)
    };
    let authority = rest.split('/').next().unwrap_or("");
    if let Ok(ip) = authority.parse::<IpAddr>() {
        endpoint.ip = Some(ip);
        endpoint.port = Some(default_port);
        return endpoint;
    }
    let (host, port) = if let Some(bracketed) = authority.strip_prefix('[') {
        let Some((host, suffix)) = bracketed.split_once(']') else { return endpoint; };
        let port = if suffix.is_empty() {
            Some(default_port)
        } else {
            suffix.strip_prefix(':').and_then(|p| p.parse::<u16>().ok())
        };
        (host, port)
    } else if let Some((host, port)) = authority.rsplit_once(':') {
        (host, port.parse::<u16>().ok())
    } else {
        (authority, Some(default_port))
    };
    endpoint.port = port.filter(|p| *p != 0);
    if let Ok(ip) = host.parse::<IpAddr>() {
        endpoint.ip = Some(ip);
    } else if !host.is_empty() && host.bytes().all(|b| b.is_ascii_alphanumeric() || b".-_".contains(&b)) {
        endpoint.name = host.into();
    } else {
        endpoint.port = None;
    }
    endpoint
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discovered_urls_use_the_service_port() {
        for (source, port) in [
            ("//192.168.1.3/share", 445),
            ("nfs://192.168.1.3/path", 2049),
            ("ftps://192.168.1.3:21/", 21),
            ("ftps+implicit://192.168.1.3/", 990),
            ("ssh://192.168.1.3:2222/", 2222),
            ("webdavs://192.168.1.3/", 443),
            ("iscsi://192.168.1.3/iqn.2026:3261", 3260),
            ("nvme+tcp://192.168.1.3:4420/nqn:1", 4420),
            ("nvme+tcp://192.168.1.3/", 8009),
        ] {
            let endpoint = parse(source);
            assert_eq!(endpoint.ip, Some("192.168.1.3".parse().unwrap()));
            assert_eq!(endpoint.port, Some(port));
            assert!(endpoint.name.is_empty());
        }
    }

    #[test]
    fn named_servers_and_invalid_ports() {
        let endpoint = parse("ftp://nas.local:2121/docs");
        assert_eq!(endpoint.ip, None);
        assert_eq!(endpoint.name, "nas.local");
        assert_eq!(endpoint.port, Some(2121));
        assert_eq!(parse("ftp://nas:0/").port, None);
        assert_eq!(parse("ftp://nas:bad/").port, None);
        assert_eq!(parse("ftp://user@nas:21/").port, None);
    }

    #[test]
    fn bracketed_ipv6() {
        let endpoint = parse("webdav://[2001:db8::1]:8080/");
        assert_eq!(endpoint.ip, Some("2001:db8::1".parse().unwrap()));
        assert_eq!(endpoint.port, Some(8080));
    }
}
