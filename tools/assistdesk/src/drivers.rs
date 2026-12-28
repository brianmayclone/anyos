//! Drivers that a session writes: their sources, building and signing by the
//! separate signer, and reading the public sources of anyOS for reference.
use std::{
    collections::BTreeMap,
    fs,
    io::{BufRead, BufReader, Write},
    os::unix::{fs::{DirBuilderExt, OpenOptionsExt}, net::UnixStream},
    path::PathBuf,
    process::Command,
    time::Duration,
};

use libassist::message::{Device, Request};
use serde_json::{json, Value};

/// Files by driver
pub type Sources = BTreeMap<String, BTreeMap<String, String>>;

const DRIVERS: usize = 40;
const FILES: usize = 40;
const BYTES: usize = 2 << 20;
/// Longest answer from the sources of anyOS
const MOST: usize = 50_000;

#[derive(Clone)]
pub struct Workshop {
    /// Socket of the signer
    pub signer: PathBuf,
    /// Checkout of anyOS. All of it is public, but only tracked files count.
    pub project: PathBuf,
    /// Checkout of `anyos-drivers`, if there is one
    pub shelf: Option<PathBuf>,
    /// Where sources are kept until the visit is over and after it
    pub folder: PathBuf,
}

fn name(text: &str) -> bool {
    (1..=40).contains(&text.len()) && text.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-') && !text.starts_with('-')
}
fn file(text: &str) -> bool {
    let stem = text.strip_suffix(".c").or(text.strip_suffix(".h")).unwrap_or("");
    (1..=40).contains(&stem.len()) && !stem.starts_with('-') && stem.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

impl Workshop {
    fn path(&self, id: &str) -> PathBuf {
        self.folder.join(format!("{id}.json"))
    }
    pub fn read(&self, id: &str) -> Sources {
        fs::read(self.path(id)).ok().and_then(|b| serde_json::from_slice(&b).ok()).map_or(Sources::new(), |v: Value| {
            let files = |v: &Value| v.as_object().into_iter().flatten().filter_map(|(n, t)| Some((n.clone(), t.as_str()?.into()))).collect();
            v.as_object().into_iter().flatten().map(|(n, f)| (n.clone(), files(f))).collect()
        })
    }
    pub fn write(&self, id: &str, driver: &str, source: &str, text: &str) -> Result<String, String> {
        if !name(driver) {
            return Err("The name of a driver has small letters, digits and hyphens".into());
        }
        if !file(source) || source == "anyos_module.h" {
            return Err("The name of a file ends with .c or .h. anyos_module.h is there already".into());
        }
        let mut all = self.read(id);
        let files = all.entry(driver.into()).or_default();
        if text.is_empty() {
            files.remove(source);
        } else {
            files.insert(source.into(), text.into());
        }
        let size: usize = files.values().map(String::len).sum();
        if files.len() > FILES || size > BYTES || all.len() > DRIVERS {
            return Err("That is too much".into());
        }
        let error = |e: std::io::Error| format!("The sources could not be kept: {e}");
        fs::DirBuilder::new().recursive(true).mode(0o700).create(&self.folder).map_err(error)?;
        let new = self.path(id).with_extension("new");
        let mut out = fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(&new).map_err(error)?;
        out.write_all(json!(all).to_string().as_bytes()).and_then(|()| out.sync_all()).map_err(error)?;
        fs::rename(new, self.path(id)).map_err(error)?;
        Ok("written".into())
    }

    /// Builds and signs. Returns what the computer needs and what the compiler
    /// said. With `stay`, the number of the computer and the version of its
    /// services, the driver may stay after the visit.
    pub fn sign(&self, id: &str, driver: &str, visit: [u8; 16], kernel: &str, device: &Device, stay: Option<([u8; 16], u32)>) -> Result<(Request, String), String> {
        let sources = self.read(id).remove(driver).ok_or("There is no driver with this name")?;
        let mut asked = json!({
            "visit": crate::store::hex(&visit), "kernel": kernel, "name": driver, "at": device.at, "vendor": device.vendor,
            "device": device.device, "class": device.class, "sources": sources,
        });
        if let Some((computer, interface)) = stay {
            asked["computer"] = json!(crate::store::hex(&computer));
            asked["interface"] = json!(interface);
        }
        let away = |e: std::io::Error| format!("The signer does not answer: {e}");
        let mut stream = UnixStream::connect(&self.signer).map_err(away)?;
        stream.set_read_timeout(Some(Duration::from_secs(90))).map_err(away)?;
        stream.write_all(format!("{asked}\n").as_bytes()).map_err(away)?;
        let mut line = String::new();
        BufReader::new(stream).read_line(&mut line).map_err(away)?;
        let answer: Value = serde_json::from_str(&line).map_err(|_| "The signer said nothing")?;
        if let Some(why) = answer["error"].as_str() {
            return Err(why.into());
        }
        let bytes = |name: &str| {
            let text = answer[name].as_str()?;
            (0..text.len() / 2).map(|i| u8::from_str_radix(text.get(2 * i..2 * i + 2)?, 16).ok()).collect::<Option<Vec<u8>>>()
        };
        let (Some(permit), Some(signature), Some(driver)) = (answer["permit"].as_str(), bytes("signature"), bytes("driver")) else {
            return Err("The signer said something else".into());
        };
        let permit = permit.into();
        let request = if stay.is_some() { Request::Keep { permit, signature, driver } } else { Request::Load { permit, signature, driver } };
        Ok((request, answer["notes"].as_str().unwrap_or("").into()))
    }

    /// The version of anyOS that the computer runs: one file, a folder, or the
    /// lines with a word.
    pub fn reference(&self, kernel: &str, path: &str, word: &str) -> Result<String, String> {
        let commit = kernel.split('+').next().unwrap_or("");
        if !(7..=40).contains(&commit.len()) || !commit.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err("The version of that computer is unknown".into());
        }
        let good = path.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'/' | b'.' | b'_' | b'-'));
        if !good || path.starts_with(['/', '-', '.']) || path.contains("..") || path.len() > 200 {
            return Err("This is no path in the project".into());
        }
        let git = |arguments: &[&str]| {
            let out = Command::new("git").arg("-C").arg(&self.project).args(arguments).env("GIT_LITERAL_PATHSPECS", "1").output();
            out.ok().filter(|o| o.status.success()).map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        };
        let place = if path.is_empty() { "drivers" } else { path };
        let text = if word.is_empty() {
            git(&["show", &format!("{commit}:{place}")])
        } else {
            git(&["grep", "-n", "-I", "-F", "-e", word, commit, "--", place])
        };
        let text = text.ok_or("Nothing was found")?;
        let mut end = text.len().min(MOST);
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        Ok(if end < text.len() { format!("{}\n[{} more bytes]", &text[..end], text.len() - end) } else { text })
    }
}

