//! Where the relay is. The parts have different addresses at Firebase, and
//! one address in tests.

use alloc::{format, string::String};

/// Nothing in here is a secret. The key only names the project, the rules of
/// the database and the functions decide who gets in.
const DATABASE: &str = "https://anyos-731a0-rda.europe-west1.firebasedatabase.app";
const FUNCTIONS: &str = "https://europe-west1-anyos-731a0.cloudfunctions.net";
const IDENTITY: &str = "https://identitytoolkit.googleapis.com";
const RENEWAL: &str = "https://securetoken.googleapis.com";
const KEY: &str = "AIzaSyBw0Dg8K6UmDZN--CtV4Xc8MgfvsOQfBwg";

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Service {
    database: String,
    functions: String,
    identity: String,
    renewal: String,
}

impl Service {
    /// "firebase", or the address of a test relay. That one has no encryption
    /// of its own, so it has to be on this computer or on the one that runs
    /// this virtual one.
    pub fn new(address: &str) -> Option<Self> {
        if address == "firebase" {
            let [database, functions, identity, renewal] = [DATABASE, FUNCTIONS, IDENTITY, RENEWAL].map(String::from);
            return Some(Self { database, functions, identity, renewal });
        }
        let (host, port) = address.strip_prefix("http://")?.split_once(':')?;
        port.parse::<u16>().ok()?;
        let one = || String::from(address);
        matches!(host, "127.0.0.1" | "10.0.2.2").then(|| Self { database: one(), functions: one(), identity: one(), renewal: one() })
    }

    /// A place in the database. `silent` leaves out the answer.
    pub fn place(&self, path: &str, token: &str, silent: bool) -> String {
        format!("{}/{path}.json?auth={token}{}", self.database, if silent { "&print=silent" } else { "" })
    }
    pub fn function(&self, name: &str) -> String {
        format!("{}/{name}", self.functions)
    }
    /// Address and body that turn the token of a function into a pass for the
    /// database. The answer has `idToken` and `refreshToken`.
    pub fn sign_in(&self, token: &str) -> (String, String) {
        let body = format!("{{\"token\":\"{token}\",\"returnSecureToken\":true}}");
        (format!("{}/v1/accounts:signInWithCustomToken?key={KEY}", self.identity), body)
    }
    /// A pass is good for an hour. The answer has `id_token`.
    pub fn renew(&self, refresh: &str) -> (String, String) {
        let body = format!("{{\"grant_type\":\"refresh_token\",\"refresh_token\":\"{refresh}\"}}");
        (format!("{}/v1/token?key={KEY}", self.renewal), body)
    }
}

/// Tokens go into addresses and JSON as they are.
pub fn token(text: &str) -> Option<&str> {
    let good = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'=' | b'~');
    (!text.is_empty() && text.len() <= 4096 && text.bytes().all(good)).then_some(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_firebase_or_this_computer() {
        assert!(Service::new("firebase").unwrap().place("a/b", "t", true).starts_with("https://"));
        assert_eq!(Service::new("http://127.0.0.1:80").unwrap().place("a", "t", false), "http://127.0.0.1:80/a.json?auth=t");
        for bad in ["", "https://example.com", "http://example.com:80", "http://127.0.0.1", "http://127.0.0.1:x", "http://127.0.0.1:80/a"] {
            assert_eq!(Service::new(bad), None, "{bad}");
        }
        assert_eq!(token("a\"b"), None);
    }
}
