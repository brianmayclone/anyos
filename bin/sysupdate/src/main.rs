//! Settings runs this in a detached process. Only machine-readable status goes
//! to stdout. Never interpret a server-provided URL or run package scripts.
#![no_std]
#![no_main]

use alloc::{format, string::String, vec::Vec};
use anyos_std::{fs, json::Value, println, process};
use libtls::crypto::{
    bignum::BigUint,
    rsa::{verify_pkcs1_v15, HashAlgorithm, RsaPublicKey},
    sha256::sha256,
};

anyos_std::entry!(main);

mod driver_index;
mod driver_update;
mod manifest;
mod transaction;
use manifest::version;

const RELEASES: &str = "https://api.github.com/repos/brianmayclone/anyos/releases/latest";
const CURRENT: &str = env!("ANYOS_VERSION");
const KEY_BYTES: usize = 384;
const TRUSTED: [&[u8; KEY_BYTES]; 2] = [
    include_bytes!("release.modulus"),
    include_bytes!("release-next.modulus"),
];
type Result<T> = core::result::Result<T, &'static str>;

fn main() {
    if let Err(code) = run() {
        println!("UPDATE ERROR {}", code);
        process::exit(1);
    }
}

fn latest() -> Result<Option<String>> {
    if !libhttp_client::init() {
        return Err("network");
    }
    let body = libhttp_client::get(RELEASES);
    match libhttp_client::last_status() {
        404 => return Ok(None),
        200 => {}
        _ => return Err("network"),
    }
    let body = body.ok_or("network")?;
    let release = Value::parse(core::str::from_utf8(&body).map_err(|_| "manifest")?)
        .map_err(|_| "manifest")?;
    let tag = release["tag_name"]
        .as_str()
        .and_then(|s| s.strip_prefix('v'))
        .ok_or("manifest")?;
    version(tag)?;
    if release["draft"].as_bool() != Some(false) || release["prerelease"].as_bool() != Some(false) {
        return Err("manifest");
    }
    Ok(Some(String::from(tag)))
}

struct Source {
    base: String,
    online: bool,
}

impl Source {
    fn path(&self, ext: &str) -> String {
        format!("{}/anyos-x86_64.{}", self.base, ext)
    }
    fn get(&self, ext: &str, limit: usize) -> Result<Vec<u8>> {
        let path = self.path(ext);
        let b = if self.online {
            let b = libhttp_client::get(&path).ok_or("network")?;
            if libhttp_client::last_status() != 200 {
                return Err("network");
            }
            b
        } else {
            let mut stat = [0; 7];
            if fs::stat(&path, &mut stat) != 0 || stat[1] as usize > limit {
                return Err("manifest");
            }
            fs::read_to_vec(&path).map_err(|_| "storage")?
        };
        if b.is_empty() || b.len() > limit {
            return Err("manifest");
        }
        Ok(b)
    }
    fn verified(&self) -> Result<Vec<u8>> {
        let data = self.get("manifest", 2 * 1024 * 1024)?;
        let sig = self.get("sig", KEY_BYTES)?;
        verify(&data, &sig)?;
        Ok(data)
    }
}

fn verify(data: &[u8], sig: &[u8]) -> Result<()> {
    let digest = sha256(data);
    if sig.len() != KEY_BYTES
        || !TRUSTED.iter().any(|&modulus| {
            if sig >= &modulus[..] {
                return false;
            }
            let key = RsaPublicKey {
                n: BigUint::from_be_bytes(modulus),
                e: BigUint::from_be_bytes(&[1, 0, 1]),
            };
            verify_pkcs1_v15(&key, sig, &digest, HashAlgorithm::Sha256)
        })
    {
        return Err("signature");
    }
    Ok(())
}

fn run() -> Result<()> {
    let mut buf = [0; 256];
    let raw = process::args(&mut buf);
    let mut args = raw.split_ascii_whitespace();
    let action = args.next().unwrap_or("check");
    if action.starts_with("driver-") {
        return driver_update::run(action, args);
    }
    let install = matches!(action, "install" | "install-local");
    if install && process::getuid() != 0 {
        return Err("admin");
    }
    let local = match action {
        "check" | "install" => None,
        "check-local" | "install-local" => Some(
            args.next()
                .filter(|s| s.starts_with('/') && s.len() <= 215)
                .ok_or("manifest")?,
        ),
        _ => return Err("manifest"),
    };
    let requested = if install {
        Some(args.next().ok_or("manifest")?)
    } else {
        None
    };
    if args.next().is_some() {
        return Err("manifest");
    }
    let release = if local.is_none() {
        let Some(tag) = latest()? else {
            println!("UPDATE NONE");
            return Ok(());
        };
        if version(&tag)? <= version(CURRENT)? {
            println!("UPDATE LATEST {}", tag);
            return Ok(());
        }
        Some(tag)
    } else {
        None
    };
    let src = match local {
        None => Source {
            base: format!(
                "https://github.com/brianmayclone/anyos/releases/download/v{}",
                release.as_deref().ok_or("manifest")?
            ),
            online: true,
        },
        Some(dir) => Source {
            base: String::from(dir),
            online: false,
        },
    };
    let data = src.verified()?;
    let plan = manifest::parse(&data)?;
    if release.as_deref().is_some_and(|s| s != plan.tag) || requested.is_some_and(|s| s != plan.tag)
    {
        return Err("manifest");
    }
    if version(plan.tag)? <= version(CURRENT)? {
        println!("UPDATE LATEST {}", plan.tag);
        return Ok(());
    }
    transaction::execute(&src, &plan, install)
}
