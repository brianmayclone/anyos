//! Disposable guest test. Inject connection failure only in this process.
//! Online requests use the real keyring service in the guest.
#![no_std]
#![no_main]
extern crate self as libkeyring;
use anyos_std::println;
use core::sync::atomic::{AtomicBool, Ordering};
static OFF: AtomicBool = AtomicBool::new(true);
pub use real_keyring::Error;
pub struct Keyring;
impl Keyring {
    pub fn connect() -> Result<real_keyring::Keyring, real_keyring::Error> {
        if OFF.load(Ordering::Relaxed) {
            Err(real_keyring::Error::Unavailable)
        } else {
            real_keyring::Keyring::connect()
        }
    }
}
mod protocol {
    pub mod imap {
        #[derive(PartialEq, Copy, Clone)]
        pub enum SpecialUse {
            Sent,
            Drafts,
            Trash,
            Archive,
            Spam,
        }
        pub struct ImapFolder {
            pub special_use: SpecialUse,
            pub name: alloc::string::String,
        }
    }
}
#[path = "../../apps/anymail/src/storage/account.rs"]
pub mod account;
#[path = "../../apps/anymail/src/mail/base64.rs"]
pub mod base64;
#[path = "../../apps/anymail/src/storage/schema.rs"]
pub mod schema;
mod mail {
    pub use crate::base64;
}
mod storage {
    pub use crate::{account, schema};
}
use storage::{account::MailConfig, schema::schema};
anyos_std::entry!(main);
fn tell(text: &str) {
    println!("MAIL_TELL {}", text);
}
fn main() {
    let s = schema();
    assert!(s.register().is_ok());
    let data = r#"{"accounts":[{"id":"probe","email":"test@example.invalid","incoming_pass":"TEST-IN","smtp_pass":"TEST-OUT"}]}"#;
    assert!(s.write_string("config/accounts_json", data).is_ok());
    let cfg = MailConfig::load("/nonexistent");
    assert!(cfg.accounts.len() == 1);
    assert!(s.read_i64("config/accounts_schema_version") == Some(0));
    assert!(s.read_string("config/accounts_json").as_deref() == Some(data));
    println!("MAIL_OFFLINE_OK");
    OFF.store(false, Ordering::Relaxed);
    assert!(cfg.try_save().is_some());
    assert!(s.read_i64("config/accounts_schema_version") == Some(1));
    assert!(s.read_string("config/accounts_json").is_none());
    for field in [
        "config/accounts/0/incoming_pass",
        "config/accounts/0/smtp_pass",
    ] {
        assert!(s.read_string(field).as_deref() == Some("keyring:v1"));
    }
    println!("MAIL_MIGRATION_OK");
    OFF.store(true, Ordering::Relaxed);
    let cfg = MailConfig::load("/nonexistent");
    assert!(cfg.accounts[0].incoming_pass.is_empty());
    assert!(cfg.accounts[0].credentials_unavailable());
    assert!(cfg.try_save().is_some());
    OFF.store(false, Ordering::Relaxed);
    let cfg = MailConfig::load("/nonexistent");
    assert!(cfg.accounts[0].incoming_pass == "TEST-IN" && cfg.accounts[0].smtp_pass == "TEST-OUT");
    cfg.save_to_path("/tmp/export.json");
    let json = anyos_std::fs::read_to_vec("/tmp/export.json").unwrap();
    assert!(!json.windows(5).any(|s| s == b"TEST-"));
    println!("MAIL_RELOAD_EXPORT_OK");
}
