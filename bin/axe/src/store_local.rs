//! Local APKs are untrusted input. Only exact releases with an AXE profile
//! may populate the executable Store slots. All other packages stay isolated.
use super::*;
use libzip::zip::ZipReader;

const LIMIT: usize = 256 * 1024 * 1024;

pub struct Checked {
    pub manifest: libaxe::ManifestInfo,
    pub signer: String,
    pub abi: &'static str,
    pub title: Option<&'static str>,
    bytes: Vec<u8>,
}
impl Checked {
    pub fn size(&self) -> usize {
        self.bytes.len()
    }

    fn from_bytes(bytes: Vec<u8>) -> Result<Self> {
        if !bytes.starts_with(b"PK\x03\x04") {
            return Err("This file is not an Android package.");
        }
        let signer = repo::verified_signer(&bytes)
            .ok_or("Missing, invalid or unsupported signature (APK v2 RSA/SHA-256 required).")?;
        let zip = ZipReader::parse(bytes).ok_or("Invalid APK archive.")?;
        let xml = repo::member(&zip, "AndroidManifest.xml", 1024 * 1024)
            .ok_or("Missing, duplicated or corrupt Android manifest.")?;
        let manifest = libaxe::manifest_info(&xml).ok_or("Malformed Android manifest.")?;
        let id = manifest.package.as_str();
        if !repo::valid_id(id) {
            return Err("Invalid Android package name.");
        }
        if manifest.split {
            return Err("Split APKs need a complete, universal APK.");
        }
        let has_lib = |prefix: &str| {
            zip.entries
                .iter()
                .any(|e| e.name.starts_with(prefix) && e.name.ends_with(".so"))
        };
        let abi = if has_lib("lib/x86_64/") {
            "x86_64"
        } else if has_lib("lib/") {
            return Err("No x86_64 libraries. AXE cannot run this CPU architecture.");
        } else {
            "Android bytecode"
        };
        if !has_lib("lib/")
            && !zip
                .entries
                .iter()
                .any(|e| e.name == "classes.dex" && e.uncompressed_size > 0)
        {
            return Err("No Android bytecode or native library found.");
        }
        let title = match id {
            AEGIS
                if signer == SIGNER
                    && zip.data.len() == APP_SIZE
                    && repo::hex(&sha256(&zip.data)) == PIN
                    && runtime_ready(crate::play::AEGIS) =>
            {
                Some("Aegis")
            }
            UNCIV
                if signer == GAME_SIGNER
                    && zip.data.len() == GAME_SIZE
                    && repo::hex(&sha256(&zip.data)) == GAME_PIN
                    && game_ready() =>
            {
                Some("Unciv")
            }
            TWO_FAS => {
                let p = original();
                (signer == p.signer
                    && zip.data.len() == p.size
                    && repo::hex(&sha256(&zip.data)) == p.digest
                    && runtime_ready(crate::play::TWO_FAS))
                .then_some("2FAS Auth")
            }
            _ => None,
        };
        Ok(Self {
            manifest,
            signer,
            abi,
            title,
            bytes: zip.data,
        })
    }

    pub fn inspect(path: &str) -> Result<Self> {
        if !path.starts_with('/')
            || path.len() > 235
            || path.chars().any(char::is_control)
            || !path
                .rsplit_once('.')
                .is_some_and(|(_, ext)| ext.eq_ignore_ascii_case("apk"))
        {
            return Err("Choose an .apk file with a shorter absolute path.");
        }
        if info(path).is_some_and(|s| s[1] as usize > LIMIT) {
            return Err("APK exceeds the 256 MiB local installation limit.");
        }
        Self::from_bytes(read(path, LIMIT)?)
    }

    pub fn install(self) -> Result<()> {
        let dir = libaxe::store_dir().ok_or("Account home unavailable")?;
        let _guard = fs::File::open_with("/System/bin/axe", fs::O_EXLOCK)
            .map_err(|_| "Another AXE transaction is running")?;
        if anyos_std::process::getuid() == 0 {
            directory("/System/axe")?;
        }
        directory(&dir)?;
        let id = &self.manifest.package;
        let target = if self.title.is_some() {
            path(&dir, id)
        } else {
            isolated(&dir, id)
        };
        let mut write = true;
        if info(&target).is_some() {
            let old = Self::from_bytes(read(&target, LIMIT)?)?;
            if old.signer != self.signer || old.manifest.package != *id {
                return Err("The installed package has a different identity or signer.");
            }
            write = old.bytes != self.bytes;
            if write && old.manifest.code >= self.manifest.code {
                return Err("Choose a newer version from the same signer.");
            }
        }
        if write {
            publish(&target, &self.bytes)?;
        }
        if self.title.is_some() {
            desktop::publish(&dir, id)
                .map_err(|_| "APK saved. Could not create the Applications shortcut.")?;
        }
        Ok(())
    }
}

fn isolated(dir: &str, id: &str) -> String {
    format!("{dir}/local-{}.apk", repo::hex(&sha256(id.as_bytes())))
}

pub fn remove(id: &str) -> Result<()> {
    if !repo::valid_id(id) {
        return Err("Invalid Android package ID");
    }
    let dir = libaxe::store_dir().ok_or("Account home unavailable")?;
    let _guard = fs::File::open_with("/System/bin/axe", fs::O_EXLOCK)
        .map_err(|_| "Another AXE transaction is running")?;
    directory(&dir)?;
    if fs::unlink(&isolated(&dir, id)) != 0 {
        return Err("No removable local package found");
    }
    Ok(())
}
