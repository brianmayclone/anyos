//! Optional PCI driver delivery uses the system trust anchors. Never accept
//! a repository, package URL or destination path supplied by a catalog.
use super::{driver_index, verify, Result, Source, CURRENT, KEY_BYTES};
use alloc::{format, string::String};
use anyos_std::{println, process, sys};
use core::fmt::Write;
use libtls::crypto::sha256::sha256;

#[allow(dead_code)]
#[path = "../../../apps/devicemanager/src/drivers.rs"]
mod drivers;
#[allow(dead_code)]
#[path = "../../../apps/devicemanager/src/model.rs"]
mod model;

fn t(en: &'static str, _: &'static str) -> &'static str {
    en
}

const REPO: &str = "https://github.com/brianmayclone/anyos/releases/download";

fn device(id: &str) -> Result<model::Hardware> {
    let list = sys::pci_devices().ok_or("device")?;
    let p = list
        .iter()
        .find(|p| {
            format!("{:04x}{:04x}", p.vendor, p.product) == id
                && model::Binding::from(p.binding).problem()
        })
        .ok_or("device")?;
    let hw = model::Hardware::Pci {
        id: [p.vendor, p.product],
        class: p.class,
        location: [p.bus, p.device, p.function],
    };
    if drivers::installed(hw) {
        return Err("installed");
    }
    Ok(hw)
}

pub fn run(action: &str, mut args: core::str::SplitAsciiWhitespace<'_>) -> Result<()> {
    let install = match action {
        "driver-check" | "driver-check-local" => false,
        "driver-install" | "driver-install-local" => true,
        _ => return Err("manifest"),
    };
    if install && process::getuid() != 0 {
        return Err("admin");
    }
    let src = if action.ends_with("-local") {
        let path = args
            .next()
            .filter(|s| s.starts_with('/') && s.len() <= 120)
            .ok_or("manifest")?;
        Source {
            base: String::from(path),
            online: false,
        }
    } else {
        Source {
            base: format!("{REPO}/drivers-v{CURRENT}"),
            online: true,
        }
    };
    let id = args
        .next()
        .filter(|s| driver_index::hex(s, 8))
        .ok_or("manifest")?;
    let expected = if install {
        Some(
            args.next()
                .filter(|s| driver_index::hex(s, 64))
                .ok_or("manifest")?,
        )
    } else {
        None
    };
    if args.next().is_some() {
        return Err("manifest");
    }
    device(id)?;
    if src.online && !libhttp_client::init() {
        return Err("network");
    }
    let index = match src.get("drivers", 1024 * 1024) {
        Err("network") if src.online && libhttp_client::last_status() == 404 => {
            return Err("unpublished")
        }
        other => other?,
    };
    let signature = src.get("drivers.sig", KEY_BYTES)?;
    verify(&index, &signature)?;
    let Some(package) = driver_index::find(&index, CURRENT, id)? else {
        println!("DRIVER NONE");
        return Ok(());
    };
    let Some(pin) = expected else {
        println!("DRIVER AVAILABLE {} {}", package.digest, package.size);
        return Ok(());
    };
    if pin != package.digest {
        return Err("changed");
    }
    let mut bytes = src.get(&format!("{pin}.ddv"), package.size)?;
    let mut digest = String::new();
    for byte in sha256(&bytes) {
        write!(digest, "{byte:02x}").unwrap();
    }
    if bytes.len() != package.size || digest != pin {
        return Err("signature");
    }
    let image = bytes.split_off(package.info);
    let hw = device(id)?;
    drivers::Bundle::install_verified(bytes, image, hw).map_err(|_| "driver")?;
    println!("{}", drivers::activate(hw, Some((&index, &signature))));
    Ok(())
}
