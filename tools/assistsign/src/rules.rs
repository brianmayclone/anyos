//! What may be signed. The kernel checks the same again on the tester's
//! computer, from the same files.
use serde_json::Value;

#[path = "../../../drivers/module/image.rs"]
#[allow(dead_code)]
mod image;
#[path = "../../../drivers/module/permit.rs"]
mod permit;
pub use permit::hex;
use permit::{Permit, Purpose};

/// Sources of one driver
const FILES: usize = 40;
const BYTES: usize = 2 << 20;

pub struct Wanted {
    pub visit: [u8; 16],
    pub kernel: String,
    pub name: String,
    pub at: (u8, u8, u8),
    pub vendor: u16,
    pub device: u16,
    pub sources: Vec<(String, String)>,
    /// The driver shall stay on this computer after the visit.
    pub stay: Option<[u8; 16]>,
}

/// Letters, digits, "-" and "_", and then .c or .h
fn file(name: &str) -> bool {
    let stem = name.strip_suffix(".c").or(name.strip_suffix(".h")).unwrap_or("");
    (1..=40).contains(&stem.len()) && !stem.starts_with('-') && stem.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

impl Wanted {
    pub fn read(v: &Value) -> Result<Self, String> {
        let number = |v: &Value, most: u64| v.as_u64().filter(|&n| n <= most).ok_or("The device is not described");
        let text = |name: &str| v[name].as_str().ok_or(format!("{name} is missing"));
        let random = |hex: &str| -> Option<[u8; 16]> {
            let bytes: Vec<u8> = (0..hex.len() / 2).filter_map(|i| u8::from_str_radix(hex.get(2 * i..2 * i + 2)?, 16).ok()).collect();
            bytes.try_into().ok().filter(|_| hex.len() == 32)
        };
        let visit = random(text("visit")?).ok_or("The visit has no number")?;
        let stay = match &v["computer"] {
            Value::Null => None,
            _ if number(&v["interface"], u32::MAX as u64)? != permit::INTERFACE as u64 => {
                return Err("The version of anyOS on that computer has other services for drivers".into());
            }
            computer => Some(computer.as_str().and_then(random).ok_or("The computer has no number")?),
        };
        let kernel = text("kernel")?;
        // A commit, and a checksum if it was built from changed sources.
        let commit = kernel.split('+').next().unwrap_or("");
        if !(7..=40).contains(&commit.len()) || !commit.bytes().all(|b| b.is_ascii_hexdigit()) || kernel.len() > 64 || !kernel.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'+') {
            return Err("The version of anyOS is unknown".into());
        }
        let name = text("name")?;
        if !(1..=40).contains(&name.len()) || name.starts_with('-') || !name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-') {
            return Err("The name may only have small letters, digits and hyphens".into());
        }
        let at = &v["at"];
        let at = (number(&at[0], 255)? as u8, number(&at[1], 31)? as u8, number(&at[2], 7)? as u8);
        let (class, subclass) = (number(&v["class"][0], 255)? as u8, number(&v["class"][1], 255)? as u8);
        if !permit::device_class(class, subclass) {
            return Err("No driver may be tried for this kind of device".into());
        }
        let sources = v["sources"].as_object().ok_or("There are no sources")?;
        let sources: Vec<(String, String)> = sources.iter().filter_map(|(n, t)| Some((n.clone(), t.as_str()?.to_string()))).collect();
        if sources.len() > FILES || sources.iter().map(|s| s.1.len()).sum::<usize>() > BYTES {
            return Err("The sources are too long".into());
        }
        if let Some((name, _)) = sources.iter().find(|s| !file(&s.0) || s.0 == "anyos_module.h") {
            return Err(format!("{name:?} is no name for a source file"));
        }
        if !sources.iter().any(|s| s.0.ends_with(".c")) {
            return Err("There is no .c file".into());
        }
        let (vendor, device) = (number(&v["vendor"], 0xffff)? as u16, number(&v["device"], 0xffff)? as u16);
        Ok(Self { visit, kernel: kernel.into(), name: name.into(), at, vendor, device, sources, stay })
    }

    /// The text to sign, if the kernel will understand it.
    pub fn permit(&self, sum: [u8; 32]) -> Result<String, String> {
        match self.stay {
            Some(computer) => self.text(Purpose::Stay { computer, interface: permit::INTERFACE }, sum),
            None => self.tried(sum),
        }
    }
    /// The one with which it was tried in this visit.
    pub fn tried(&self, sum: [u8; 32]) -> Result<String, String> {
        self.text(Purpose::Visit { number: self.visit, kernel: self.kernel.clone() }, sum)
    }
    fn text(&self, purpose: Purpose, sum: [u8; 32]) -> Result<String, String> {
        let permit = Permit { purpose, name: self.name.clone(), at: self.at, vendor: self.vendor, device: self.device, sum };
        let text = permit.text();
        (Permit::parse(text.as_bytes()) == Some(permit)).then_some(text).ok_or("The permission makes no sense".into())
    }
}

/// Links it as the kernel does and refuses every service that is not on the list.
pub fn services(file: &[u8]) -> Result<(), String> {
    const BASE: u64 = 0xffff_ffff_b000_0000;
    let module = image::Module::parse(file).map_err(|e| e.to_string())?;
    let mut copy = vec![0; module.layout.pages() * image::PAGE];
    let lookup = |name: &str| permit::service(name).then_some(BASE - 0x1000);
    module.link(&mut copy, BASE, &lookup).map_err(|e| e.to_string())?;
    for name in ["anyos_module_init", "anyos_module_exit"] {
        module.export(name, BASE).ok_or(format!("{name} is missing"))?;
    }
    Ok(())
}
