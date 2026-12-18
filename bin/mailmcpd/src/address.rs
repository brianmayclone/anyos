// SPDX-License-Identifier: MIT
/// Deliberately limited to an unquoted ASCII mailbox and DNS-style domain.
pub fn valid(email: &str) -> bool {
    let Some((user, domain)) = email.split_once('@') else {
        return false;
    };
    email.len() <= 128
        && !user.is_empty()
        && user.len() <= 64
        && !user.starts_with('.')
        && !user.ends_with('.')
        && !user.contains("..")
        && user
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"._+-".contains(&c))
        && domain.contains('.')
        && domain.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || c == b'-')
        })
}

#[cfg(test)]
mod tests {
    use super::valid;
    #[test]
    fn local_profiles_accept_simple_addresses() {
        for email in ["demo@example.invalid", "a.b+c@sub.domain.test"] {
            assert!(valid(email));
        }
    }

    #[test]
    fn malformed_addresses_and_arguments_are_rejected() {
        for email in [
            "@example.invalid",
            "a@b",
            "a@x..com",
            "a@-x.com",
            "a@@x.test",
            "x@domain.test --options",
            "a@x.test\n",
            "a/b@x.test",
            "..@x.test",
            "a@x.test\0",
        ] {
            assert!(!valid(email), "{email:?}");
        }
        assert!(!valid(&format!("{}@example.invalid", "x".repeat(65))));
    }
}
