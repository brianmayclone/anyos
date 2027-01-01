//! Optional PCI bundles. Reuse the kernel's manifest and image checks, but
//! never execute a driver in the manager. Only the kernel can activate an approved package.
use super::{model::Hardware, t};
use alloc::{format, string::String, vec, vec::Vec};
use anyos_std::{fs, process};

#[allow(dead_code)]
#[path = "../../../kernel/src/drivers/kdrv/abi.rs"]
mod abi;
#[path = "../../../kernel/src/drivers/kdrv/catalog.rs"]
mod catalog;
#[allow(dead_code)]
#[path = "../../../libs/libtls/src/crypto/sha256.rs"]
mod digest;
#[allow(dead_code)]
#[path = "../../../kernel/src/drivers/kdrv/image.rs"]
mod image;

const ROOT: &str = "/System/Drivers/system";
const MAX_IMAGE: usize = 16 * 1024 * 1024;
type Result<T> = core::result::Result<T, &'static str>;

fn invalid() -> &'static str {
    t(
        "Invalid or incompatible PCI driver.",
        "Ungültiger oder inkompatibler PCI-Treiber.",
    )
}

fn read(path: &str, limit: usize) -> Result<Vec<u8>> {
    let mut stat = [0; 7];
    if path.len() > 255
        || path.contains('\0')
        || fs::lstat(path, &mut stat) != 0
        || stat[0] != 0
        || stat[2] & 1 != 0
        || stat[1] == 0
        || stat[1] as usize > limit
    {
        return Err(invalid());
    }
    let mut data = vec![0; stat[1] as usize];
    let fd = fs::open(path, 0);
    if fd == u32::MAX {
        return Err(invalid());
    }
    let mut n = 0;
    while n < data.len() {
        let got = fs::read(fd, &mut data[n..]) as usize;
        if got == 0 || got > data.len() - n {
            break;
        }
        n += got;
    }
    fs::close(fd);
    if n != data.len() {
        return Err(invalid());
    }
    Ok(data)
}

pub fn path(hw: Hardware) -> Option<String> {
    let Hardware::Pci { id: [v, d], .. } = hw else {
        return None;
    };
    Some(format!("{ROOT}/managed-{v:04x}-{d:04x}.ddv"))
}

pub fn installed(hw: Hardware) -> bool {
    path(hw).is_some_and(|p| fs::lstat(&p, &mut [0; 7]) == 0)
}

pub fn activate(hw: Hardware, proof: Option<(&[u8], &[u8])>) -> &'static str {
    let Hardware::Pci { id, .. } = hw else {
        return "DRIVER INSTALLED";
    };
    match anyos_std::sys::activate_pci_driver(id, proof) {
        0 => "DRIVER ACTIVE",
        1 => "DRIVER PARTIAL",
        -16 => "DRIVER BUSY",
        -13 => "DRIVER REJECTED",
        -19 => "DRIVER ABSENT",
        _ => "DRIVER INSTALLED",
    }
}

pub fn activation_message(status: &str) -> Option<&'static str> {
    Some(match status {
        "DRIVER ACTIVE" => t(
            "Driver active. Your device is ready.",
            "Treiber aktiv. Das Gerät ist einsatzbereit.",
        ),
        "DRIVER PARTIAL" => t(
            "Some devices need a restart.",
            "Einige Geräte benötigen einen Neustart.",
        ),
        "DRIVER BUSY" => t(
            "Installed. Device busy or initialization failed. Restart to retry.",
            "Installiert. Gerät belegt oder Start fehlgeschlagen. Neu starten.",
        ),
        "DRIVER REJECTED" => t(
            "Installed. Live activation was not authorized.",
            "Installiert. Sofortige Aktivierung nicht freigegeben.",
        ),
        "DRIVER ABSENT" => t(
            "Installed. Device no longer present.",
            "Installiert. Gerät nicht mehr vorhanden.",
        ),
        "DRIVER INSTALLED" => t(
            "Restart required for this driver.",
            "Für diesen Treiber ist ein Neustart erforderlich.",
        ),
        _ => return None,
    })
}

pub struct Bundle {
    info: Vec<u8>,
    data: Vec<u8>,
    exec: String,
    /// Where it was found, empty for one from the network
    folder: String,
}

fn valid_exec(exec: &str) -> bool {
    exec.ends_with(".kdrv")
        && exec
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
}

impl Bundle {
    pub fn load(folder: &str, hw: Hardware) -> Result<Self> {
        let info = read(&format!("{folder}/Info.conf"), 16384)?;
        let manifest = catalog::parse(core::str::from_utf8(&info).map_err(|_| invalid())?)
            .ok_or_else(invalid)?;
        let exec = manifest.exec.as_str();
        if !valid_exec(exec) {
            return Err(invalid());
        }
        let data = read(&format!("{folder}/{exec}"), MAX_IMAGE)?;
        let mut bundle = Self::validate(info, data, hw, false)?;
        bundle.folder = folder.into();
        Ok(bundle)
    }
    pub fn folder(&self) -> &str {
        &self.folder
    }

    fn validate(info: Vec<u8>, data: Vec<u8>, hw: Hardware, online: bool) -> Result<Self> {
        let Hardware::Pci {
            id: [v, d],
            class: [a, b, c],
            ..
        } = hw
        else {
            return Err(invalid());
        };
        let text = core::str::from_utf8(&info).map_err(|_| invalid())?;
        let manifest = catalog::parse(text).ok_or_else(invalid)?;
        let rank = manifest.rank((v, d), (a, b, c)).ok_or_else(invalid)?;
        if !valid_exec(&manifest.exec) {
            return Err(invalid());
        }
        // A catalog entry for one ID must not bind to a wider PCI class.
        if online {
            let keys = text
                .lines()
                .filter_map(|line| line.split_once('=').map(|(key, _)| key.trim()));
            if rank != 3
                || keys
                    .filter(|key| matches!(*key, "match" | "match_class"))
                    .count()
                    != 1
            {
                return Err(invalid());
            }
        }
        let layout =
            image::prepare(&mut data.clone(), 0, MAX_IMAGE as u64).map_err(|_| invalid())?;
        if !manifest.accepts_image(layout.abi) || (online && layout.abi != abi::ABI_V2) {
            return Err(invalid());
        }
        Ok(Self {
            info,
            data,
            exec: manifest.exec,
            folder: String::new(),
        })
    }

    /// Name from the manifest, or the file name of the driver
    pub fn name(&self) -> &str {
        let text = core::str::from_utf8(&self.info).unwrap_or("");
        let name = text.lines().find_map(|l| l.strip_prefix("name="));
        name.map(str::trim).unwrap_or(&self.exec)
    }

    /// Identifies both files, so that nobody can exchange them after a choice.
    pub fn digest(&self) -> String {
        let parts = [digest::sha256(&self.info), digest::sha256(&self.data)].concat();
        digest::sha256(&parts).iter().map(|b| format!("{b:02x}")).collect()
    }

    /// The system lists this package as one that may run.
    pub fn approved(&self) -> bool {
        // Pin both files. Changing a PCI match rule must invalidate approval too.
        let Ok(list) = read("/System/Drivers/approved.sha256", 256 * 1024) else {
            return false;
        };
        let mut line = String::new();
        use core::fmt::Write;
        for data in [&self.info, &self.data] {
            for byte in digest::sha256(data) {
                let _ = write!(line, "{byte:02x}");
            }
        }
        list.split(|b| *b == b'\n')
            .any(|entry| entry == line.as_bytes())
    }

    pub fn apply(&self, hw: Hardware, remove: bool) -> Result<()> {
        self.commit(hw, remove, false)
    }

    /// The caller in sysupdate authenticates the exact bytes with the release key.
    pub fn install_verified(info: Vec<u8>, data: Vec<u8>, hw: Hardware) -> Result<()> {
        Self::validate(info, data, hw, true)?.commit(hw, false, true)
    }

    fn commit(&self, hw: Hardware, remove: bool, signed: bool) -> Result<()> {
        if process::getuid() != 0 {
            return Err(t(
                "Administrator access required.",
                "Administratorrechte erforderlich.",
            ));
        }
        let dest = path(hw).ok_or_else(invalid)?;
        let stage = format!("{dest}.pending");
        let fail = t(
            "Driver changes could not be saved.",
            "Treiberänderungen konnten nicht gespeichert werden.",
        );
        if fs::lstat(&stage, &mut [0; 7]) == 0 {
            return Err(fail);
        }
        let info = format!("{stage}/Info.conf");
        let binary = format!("{stage}/{}", self.exec);
        if remove {
            let current = Self::load(&dest, hw)?;
            if current.info != self.info
                || current.data != self.data
                || fs::rename(&dest, &stage) != 0
            {
                return Err(fail);
            }
            fs::sync();
        } else {
            if !signed && !self.approved() {
                return Err(t(
                    "This package is not approved by the system.",
                    "Das System hat dieses Paket nicht freigegeben.",
                ));
            }
            if installed(hw) || fs::mkdir(&stage) != 0 {
                return Err(fail);
            }
            if fs::write_bytes(&binary, &self.data).is_ok()
                && fs::write_bytes(&info, &self.info).is_ok()
            {
                fs::sync();
                if let Ok(check) = Self::load(&stage, hw) {
                    if check.info == self.info
                        && check.data == self.data
                        && !installed(hw)
                        && fs::rename(&stage, &dest) == 0
                    {
                        fs::sync();
                        return Ok(());
                    }
                }
            }
        }
        let a = fs::unlink(&info);
        let b = fs::unlink(&binary);
        let c = fs::unlink(&stage);
        fs::sync();
        if remove && a == 0 && b == 0 && c == 0 {
            Ok(())
        } else {
            Err(fail)
        }
    }
}
