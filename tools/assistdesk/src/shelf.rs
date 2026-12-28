//! Puts drivers that may stay on a tester's computer into the checkout of the
//! private repository `anyos-drivers`, whose README has the structure. It only
//! commits there. The developer reads them before they are pushed, because the
//! session wrote every line.
use std::{collections::BTreeMap, fs, path::{Path, PathBuf}, process::Command};

use serde_json::{json, Value};

/// Serial numbers and the like never belong there. Nothing of the ticket is
/// handed over, so only what the session wrote can hold any.
pub struct Driver<'a> {
    pub name: &'a str,
    /// Such as `10ec:525a`
    pub device: String,
    pub about: &'a str,
    pub proof: &'a str,
    pub kernel: &'a str,
    pub sources: &'a BTreeMap<String, String>,
}

/// Returns the folder.
pub fn put(checkout: &Path, driver: &Driver) -> Result<PathBuf, String> {
    let error = |e: std::io::Error| format!("{}: {e}", checkout.display());
    let device = format!("pci {}", driver.device);
    // One that the developer has already judged, or for another device, stays as
    // it is.
    let free = |place: &Path| {
        let known = fs::read(place.join("driver.json")).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok());
        known.map_or(!place.exists(), |k| k["state"] == "kept" && k["devices"] == json!([device]))
    };
    let names = std::iter::once(driver.name.to_string()).chain((2..100).map(|n| format!("{}-{n}", driver.name)));
    let name = names.into_iter().find(|n| free(&checkout.join("drivers").join(n))).ok_or("There are too many drivers with this name")?;
    let inside = format!("drivers/{name}");
    let place = checkout.join(&inside);
    // Files that the new version no longer has
    if place.exists() {
        fs::remove_dir_all(&place).map_err(error)?;
    }
    fs::create_dir_all(&place).map_err(error)?;
    let about = json!({
        "name": name, "devices": [device], "about": driver.about, "state": "kept",
        "kernel": driver.kernel, "result": "works", "proof": driver.proof,
    });
    fs::write(place.join("driver.json"), format!("{about:#}\n")).map_err(error)?;
    for (file, text) in driver.sources {
        fs::write(place.join(file), text).map_err(error)?;
    }
    let git = |arguments: &[&str]| {
        let out = Command::new("git").arg("-C").arg(checkout).args(["-c", "user.name=Remote Driver Assistance", "-c", "user.email=visit@invalid"]).args(arguments).output();
        match out {
            Ok(o) if o.status.success() => Ok(o.stdout),
            Ok(o) => Err(String::from_utf8_lossy(&o.stderr).trim().to_string()),
            Err(e) => Err(e.to_string()),
        }
    };
    git(&["add", "-A", "--", &inside])?;
    // The same once more is no commit.
    if !git(&["diff", "--cached", "--name-only", "--", &inside])?.is_empty() {
        git(&["commit", "-q", "-m", &format!("{name}: from a visit, for {device}"), "--", &inside])?;
    }
    Ok(place)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_judged_driver_is_not_replaced() {
        let folder = std::env::temp_dir().join(format!("assist-shelf-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        assert!(Command::new("git").args(["init", "-q"]).arg(&folder).status().unwrap().success());
        let sources = |text: &str| BTreeMap::from([("driver.c".to_string(), text.to_string())]);
        let give = |sources: &BTreeMap<String, String>, device: &str| {
            put(&folder, &Driver { name: "reader", device: device.into(), about: "A card reader", proof: "10 MB", kernel: "0123abcd", sources }).unwrap()
        };
        let commits = || String::from_utf8(Command::new("git").arg("-C").arg(&folder).args(["rev-list", "--count", "HEAD"]).output().unwrap().stdout).unwrap();
        let first = give(&sources("one"), "10ec:525a");
        assert_eq!(give(&sources("one"), "10ec:525a"), first);
        assert_eq!(commits(), "1\n");
        assert_eq!(give(&sources("two"), "10ec:525a"), first);
        assert_eq!((commits().as_str(), fs::read_to_string(first.join("driver.c")).unwrap().as_str()), ("2\n", "two"));
        assert!(give(&sources("three"), "10ec:5260").ends_with("reader-2"));
        let json = fs::read_to_string(first.join("driver.json")).unwrap().replace("\"kept\"", "\"taken\"");
        fs::write(first.join("driver.json"), json).unwrap();
        assert!(give(&sources("four"), "10ec:525a").ends_with("reader-3"));
        assert_eq!(fs::read_to_string(first.join("driver.c")).unwrap(), "two");
        fs::remove_dir_all(folder).unwrap();
    }
}
