//! Debian signs the list of its files, `InRelease`. The digests in it lead to
//! the package list, and that one has the digests of all packages.
use alloc::{string::String, vec::Vec};
use libmailcrypt::{
    codec::pem_blocks,
    hash::Hash,
    pgp::verify_detached,
    pgp_key::{packet, parse_certs, read_packets, Cert},
};

/// As published at https://ftp-master.debian.org/keys.html.
const KEYS: [&str; 3] = [
    include_str!("../keys/debian-archive-key-12.asc"),
    include_str!("../keys/debian-archive-key-13.asc"),
    include_str!("../keys/debian-release-12.asc"),
];

const BEGIN: &str = "-----BEGIN PGP SIGNED MESSAGE-----";
const SIGNATURE: &str = "-----BEGIN PGP SIGNATURE-----";

/// The signed text of an `InRelease` for this suite.
pub(crate) struct Release(String);

impl Release {
    /// None unless Debian signed it.
    pub fn open(file: &[u8], suite: &str) -> Option<Self> {
        let keys: Vec<Cert> = KEYS.iter().filter_map(|key| certs(key)).flatten().collect();
        Self::open_with(file, suite, &keys)
    }

    fn open_with(file: &[u8], suite: &str, keys: &[Cert]) -> Option<Self> {
        let (text, signature) = split(core::str::from_utf8(file).ok()?)?;
        if !signed(&text, signature, keys) {
            return None;
        }
        let release = Self(text);
        // A signed list of another suite is not an answer.
        [release.field("Codename"), release.field("Suite")].contains(&Some(suite)).then_some(release)
    }

    fn field(&self, name: &str) -> Option<&str> {
        self.0.lines().find_map(|line| line.strip_prefix(name)?.strip_prefix(": ")).map(str::trim)
    }

    pub fn by_hash(&self) -> bool {
        self.field("Acquire-By-Hash") == Some("yes")
    }

    /// SHA-256 digest in hexadecimal and size of a file below the suite.
    pub fn file(&self, path: &str) -> Option<(&str, usize)> {
        let mut lines = self.0.lines().skip_while(|line| *line != "SHA256:").skip(1);
        lines.by_ref().take_while(|line| line.starts_with(' ')).find_map(|line| {
            let mut words = line.split_ascii_whitespace();
            let (digest, size, name) = (words.next()?, words.next()?, words.next()?);
            (name == path && digest.len() == 64).then_some((digest, size.parse().ok()?))
        })
    }
}

/// Whether these are the bytes with this digest in hexadecimal.
pub(crate) fn matches(data: &[u8], digest: &str) -> bool {
    use libtls::crypto::sha256::sha256;
    digest.len() == 64 && libmailcrypt::codec::hex(&sha256(data)).eq_ignore_ascii_case(digest)
}

fn certs(armored: &str) -> Option<Vec<Cert>> {
    parse_certs(&pem_blocks(armored).into_iter().next()?.1).ok()
}

/// The text without the marks of the signed message, and its signatures.
fn split(file: &str) -> Option<(String, &str)> {
    let rest = file.strip_prefix(BEGIN)?;
    let mut text = String::with_capacity(rest.len());
    let mut at = BEGIN.len();
    let mut header = true;
    for line in rest.split_inclusive('\n') {
        let start = at;
        at += line.len();
        let line = line.trim_end_matches(['\n', '\r', ' ', '\t']);
        if header {
            // The rest of the first line, then "Hash: ...", then an empty line.
            header = start == BEGIN.len() || !line.is_empty();
            if header && start != BEGIN.len() && !line.starts_with("Hash: ") {
                return None;
            }
            continue;
        }
        if line == SIGNATURE {
            text.pop();
            return Some((text, &file[start..]));
        }
        let line = match line.strip_prefix("- ") {
            Some(line) => line,
            None if line.starts_with('-') => return None,
            None => line,
        };
        text.push_str(line);
        text.push('\n');
    }
    None
}

/// One good signature is enough. Others may come from keys that are newer than
/// this system or use methods it does not know.
fn signed(text: &str, signature: &str, keys: &[Cert]) -> bool {
    let Some((_, data)) = pem_blocks(signature).into_iter().next() else { return false };
    let Ok(packets) = read_packets(&data) else { return false };
    packets.iter().filter(|p| p.tag == 2).any(|p| {
        // Version 4, over a text, with a digest that nobody can forge.
        let [4, 1, _, hash, ..] = p.body[..] else { return false };
        matches!(Hash::from_pgp_id(hash), Some(Hash::Sha256 | Hash::Sha384 | Hash::Sha512))
            && verify_detached(&packet(p.tag, &p.body), text.as_bytes(), keys)
                .is_ok_and(|checks| checks.iter().any(|c| c.valid))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Signed with a key made for this test, by GnuPG.
    const KEY: &str = include_str!("../tests/release/key.asc");
    const FILE: &str = include_str!("../tests/release/InRelease");
    const DIGEST: &str = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";

    fn open(file: &str, suite: &str) -> Option<Release> {
        Release::open_with(file.as_bytes(), suite, &certs(KEY).unwrap())
    }

    #[test]
    fn debian_keys() {
        let ids: Vec<String> = KEYS.iter().map(|k| certs(k).unwrap()[0].fingerprint_hex().to_uppercase()).collect();
        assert_eq!(ids, [
            "B8B80B5B623EAB6AD8775C45B7C5D7D6350947F8",
            "04B54C3CDCA79751B16BC6B5225629DF75B188BD",
            "4D64FEC119C2029067D6E791F8D2585B8783D481",
        ]);
    }

    #[test]
    fn signed_list() {
        let release = open(FILE, "bookworm").unwrap();
        assert!(release.by_hash() && open(FILE, "oldstable").is_some());
        assert_eq!(release.file("main/binary-amd64/Packages"), Some((DIGEST, 0)));
        assert_eq!(release.file("main/binary-amd64/Packages.gz"), None);
        assert!(matches(b"", DIGEST) && !matches(b"x", DIGEST) && !matches(b"", ""));
        assert!(open(&FILE.replace('\n', "\r\n"), "bookworm").is_some());
    }

    #[test]
    fn everything_else_is_refused() {
        assert!(open(FILE, "trixie").is_none());
        assert!(Release::open(FILE.as_bytes(), "bookworm").is_none(), "signed by somebody else");
        for (from, to) in [
            ("e3b0", "e3b1"),
            ("Codename: bookworm", "Codename: bookworm\nExtra: 1"),
            ("Hash: SHA256", "Hash: SHA256\nCodename: x"),
            (SIGNATURE, "-----BEGIN PGP SIGNATURES-----"),
            (BEGIN, "x\n-----BEGIN PGP SIGNED MESSAGE-----"),
        ] {
            assert!(FILE.contains(from));
            assert!(open(&FILE.replacen(from, to, 1), "bookworm").is_none(), "{to}");
        }
        for file in ["", BEGIN, &FILE[..FILE.len() / 2], "Codename: bookworm\n"] {
            assert!(open(file, "bookworm").is_none());
        }
    }
}
