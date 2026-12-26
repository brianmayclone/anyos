//! What Git says about servers that want to know who is there.
use alloc::string::String;

#[derive(Clone, Debug, PartialEq)]
pub struct Refusal {
    /// Such as `https://example.org:8443`, without a name.
    pub server: String,
    /// The name in the address of the repository, if there is one.
    pub name: String,
}

/// The server that has refused a command for want of a valid sign-in.
pub fn refused(output: &str) -> Option<Refusal> {
    const SAYS: [&str; 3] = ["could not read Username for '", "could not read Password for '", "Authentication failed for '"];
    let address = output.lines().find_map(|line| {
        let start = SAYS.iter().find_map(|says| line.find(says).map(|at| at + says.len()))?;
        line[start..].split('\'').next()
    })?;
    let (protocol, rest) = address.split_once("://").filter(|p| matches!(p.0, "https" | "http"))?;
    let place = rest.split('/').next().unwrap_or(rest);
    let (name, host) = place.rsplit_once('@').unwrap_or(("", place));
    // It becomes an argument.
    if host.is_empty() || !host.bytes().all(|b| b.is_ascii_alphanumeric() || b".-:_".contains(&b)) {
        return None;
    }
    let name = name.split(':').next().unwrap_or(name);
    Some(Refusal { server: alloc::format!("{protocol}://{host}"), name: decoded(name) })
}

fn decoded(name: &str) -> String {
    let mut out = alloc::vec::Vec::new();
    let mut rest = name.as_bytes();
    while let [first, tail @ ..] = rest {
        let byte = tail.get(..2).filter(|_| *first == b'%').and_then(|h| core::str::from_utf8(h).ok())
            .and_then(|h| u8::from_str_radix(h, 16).ok());
        out.push(byte.unwrap_or(*first));
        rest = if byte.is_some() { &tail[2..] } else { tail };
    }
    String::from_utf8(out).unwrap_or_default()
}

/// Whether others on the way can read what goes to this server.
pub fn is_open(server: &str) -> bool {
    server.starts_with("http://")
}

/// The part of the address that people know.
pub fn host(server: &str) -> &str {
    server.split_once("://").map_or(server, |p| p.1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn is(server: &str, name: &str) -> Option<Refusal> {
        Some(Refusal { server: server.into(), name: name.into() })
    }

    #[test]
    fn servers_that_refuse() {
        assert_eq!(
            refused("fatal: could not read Username for 'https://example.org': No such device or address\n"),
            is("https://example.org", "")
        );
        assert_eq!(
            refused("fatal: could not read Password for 'https://ada%40example.org@git.example.org:8443': terminal prompts disabled"),
            is("https://git.example.org:8443", "ada@example.org")
        );
        assert_eq!(
            refused("remote: Use a token.\nfatal: Authentication failed for 'http://10.0.2.2:3000/team/there.git/'"),
            is("http://10.0.2.2:3000", "")
        );
    }

    #[test]
    fn other_failures() {
        assert_eq!(refused("fatal: repository 'https://example.org/x/' not found"), None);
        assert_eq!(refused("git@example.org: Permission denied (publickey)."), None);
        assert_eq!(refused("fatal: could not read Username for 'https://a b/': no"), None);
        assert_eq!(refused("fatal: Authentication failed for 'ftp://example.org/'"), None);
    }

    #[test]
    fn names_for_people() {
        assert_eq!(host("https://example.org:8443"), "example.org:8443");
        assert!(is_open("http://example.org") && !is_open("https://example.org"));
    }
}
