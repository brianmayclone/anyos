// SPDX-License-Identifier: MIT
#[cfg(test)]
extern crate alloc;
use alloc::{format, string::String};
pub const PATH: &str = "/System/etc/accounts/entra.conf";

pub struct Config {
    pub client_id: String,
    pub tenant: String,
}

fn guid(s: &str) -> bool {
    s.len() == 36
        && s.bytes().enumerate().all(|(i, b)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                b == b'-'
            } else {
                b.is_ascii_hexdigit()
            }
        })
}

impl Config {
    pub fn parse(text: &str) -> Option<Self> {
        let mut client = None;
        let mut tenant = None;
        for line in text.lines() {
            let Some((key, value)) = line.trim().split_once('=') else {
                continue;
            };
            let value = value.trim();
            match key.trim() {
                "client_id" | "microsoft_client_id" => {
                    if client.replace(value).is_some() {
                        return None;
                    }
                }
                "tenant" => {
                    if tenant.replace(value).is_some() {
                        return None;
                    }
                }
                _ => {}
            }
        }
        let client_id = client?;
        let tenant = tenant.unwrap_or("common");
        if !guid(client_id)
            || !(guid(tenant) || matches!(tenant, "common" | "organizations" | "consumers"))
        {
            return None;
        }
        Some(Self {
            client_id: client_id.into(),
            tenant: tenant.into(),
        })
    }

    pub fn authorize_url(&self) -> String {
        format!(
            "https://login.microsoftonline.com/{}/oauth2/v2.0/authorize",
            self.tenant
        )
    }
    pub fn token_url(&self) -> String {
        format!(
            "https://login.microsoftonline.com/{}/oauth2/v2.0/token",
            self.tenant
        )
    }
}

#[cfg(not(test))]
pub fn config() -> Option<Config> {
    let mut buf = [0; 512];
    let len = anyos_std::env::get("HOME", &mut buf) as usize;
    let home = core::str::from_utf8(buf.get(..len)?).ok()?;
    let user = format!("{}/.accounts/entra.conf", home);
    for path in [user.as_str(), PATH, "/System/etc/anymail/oauth.conf"] {
        if let Ok(bytes) = anyos_std::fs::read_to_vec(path) {
            return Config::parse(core::str::from_utf8(&bytes).ok()?);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    const ID: &str = "11111111-2222-4333-8444-555555555555";

    #[test]
    fn legacy_defaults_to_common() {
        let c = Config::parse(&format!("microsoft_client_id={ID}")).unwrap();
        assert_eq!(c.client_id, ID);
        assert_eq!(
            c.authorize_url(),
            "https://login.microsoftonline.com/common/oauth2/v2.0/authorize"
        );
    }
    #[test]
    fn supports_tenant_specific_login() {
        for tenant in ["organizations", "consumers", ID] {
            let c = Config::parse(&format!("client_id={ID}\ntenant={tenant}")).unwrap();
            assert_eq!(
                c.token_url(),
                format!("https://login.microsoftonline.com/{tenant}/oauth2/v2.0/token")
            );
        }
    }
    #[test]
    fn fails_closed() {
        assert!(Config::parse("").is_none());
        assert!(Config::parse("client_id=bad").is_none());
        for v in [
            "tenant=",
            "tenant=a/b",
            "tenant=common?x",
            "tenant=common\ntenant=consumers",
            "microsoft_client_id=duplicate",
        ] {
            assert!(Config::parse(&format!("client_id={ID}\n{v}")).is_none());
        }
    }
}
