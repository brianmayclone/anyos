//! Addresses of repositories, and what Git tells while it copies one.
use alloc::string::String;

/// What was entered as Git takes it. People also paste whole commands.
pub fn address(text: &str) -> Option<&str> {
    let text = text.trim();
    let text = text.strip_prefix("git clone ").unwrap_or(text).trim();
    let known = text.contains("://") || text.starts_with('/') || text.split_once(':').is_some_and(|(host, path)| {
        !host.is_empty() && !host.contains('/') && !path.is_empty()
    });
    // It becomes an argument, which cannot contain spaces.
    let plain = text.bytes().all(|b| b.is_ascii_graphic() && !b"'\"\\`".contains(&b));
    (known && plain && !text.starts_with('-') && !text.contains("::")).then_some(text)
}

/// The folder that Git would make for this address.
pub fn name(address: &str) -> Option<&str> {
    let path = address.split_once("://").map_or(address, |p| p.1);
    let path = path.split(['?', '#']).next()?.trim_end_matches('/');
    let path = path.strip_suffix("/.git").unwrap_or(path);
    let (_, name) = path.rsplit_once(['/', ':'])?;
    let name = name.strip_suffix(".git").unwrap_or(name);
    valid_name(name).then_some(name)
}

pub fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with(['-', '.'])
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.+".contains(&b))
}

/// How far a copy is, from 0 to 100. Git counts every step on its own.
pub fn percent(output: &str) -> u32 {
    const STEPS: [(&str, u32, u32); 3] =
        [("Receiving objects:", 0, 80), ("Resolving deltas:", 80, 10), ("Updating files:", 90, 9)];
    output.split(['\r', '\n']).filter_map(|line| {
        let (_, from, width) = STEPS.iter().find(|step| line.starts_with(step.0))?;
        let share: u32 = line.split_once('%')?.0.rsplit([' ', ':']).next()?.parse().ok()?;
        Some(from + share.min(100) * width / 100)
    }).max().unwrap_or(0)
}

/// Why there is no copy, in words for people if the reason is a common one.
pub fn problem(output: &str) -> Option<&'static str> {
    let says = |texts: &[&str]| texts.iter().any(|text| output.contains(text));
    if says(&["Permission denied (publickey", "Host key verification failed", "cannot run ssh"]) {
        Some("This address needs a key for SSH. Try the one that begins with https.")
    } else if says(&["Could not resolve host", "Failed to connect", "Connection refused", "Connection timed out", "Could not connect"]) {
        Some("The server cannot be reached.")
    } else if says(&["certificate"]) {
        Some("The certificate of the server is not valid.")
    } else if says(&["No space left"]) {
        Some("There is not enough space.")
    } else if says(&["not found", "does not exist", "does not appear to be a git repository"]) {
        Some("There is no repository at this address.")
    } else {
        None
    }
}

/// What Git itself says about a failure.
pub fn reason(output: &str) -> String {
    let lines = || output.split(['\r', '\n']).map(str::trim).filter(|line| !line.is_empty());
    let line = lines().find_map(|line| line.strip_prefix("fatal: ")).or(lines().last());
    line.unwrap_or("").into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses() {
        for good in ["https://example.org/team/there.git", "git@example.org:team/there.git", "/home/there.git", "ssh://a@b:22/there"] {
            assert_eq!(address(good), Some(good));
            assert_eq!(name(good), Some("there"));
        }
        assert_eq!(address("  git clone https://example.org/x \n"), Some("https://example.org/x"));
        for bad in ["", "there", "--upload-pack=x:y", "https://a b/c", "ext::sh -c x", "ext::x", "a/b:c", "https://a/`x`"] {
            assert_eq!(address(bad), None, "{bad}");
        }
    }

    #[test]
    fn folders() {
        assert_eq!(name("https://example.org/team/there/"), Some("there"));
        assert_eq!(name("https://example.org/there/.git"), Some("there"));
        assert_eq!(name("https://example.org/a/there.git?x=1"), Some("there"));
        assert_eq!(name("host:there"), Some("there"));
        assert_eq!(name("https://example.org/.."), None);
        assert_eq!(name("https://example.org/"), None);
        assert!(!valid_name("a b") && !valid_name("-x") && !valid_name("a/b"));
    }

    #[test]
    fn progress() {
        assert_eq!(percent("Cloning into 'x'...\nremote: Counting objects: 100% (9/9)\n"), 0);
        assert_eq!(percent("Receiving objects:  10% (1/9)\rReceiving objects:  50% (5/9), 1 MiB\r"), 40);
        assert_eq!(percent("Receiving objects: 100% (9/9), done.\nResolving deltas:  50% (1/2)\r"), 85);
        assert_eq!(percent("Updating files: 100% (9/9), done.\nReceiving objects:   1% (1/99)\r"), 99);
    }

    #[test]
    fn problems() {
        assert_eq!(problem("fatal: repository 'https://a/b/' not found"), Some("There is no repository at this address."));
        assert_eq!(problem("fatal: unable to access 'x': Could not resolve host: a"), Some("The server cannot be reached."));
        assert!(problem("git@a: Permission denied (publickey).\nfatal: Could not read from remote repository.").unwrap().contains("SSH"));
        assert_eq!(problem("fatal: early EOF"), None);
        assert_eq!(reason("Cloning into 'x'...\nfatal: early EOF\nmore\n"), "early EOF");
    }
}
