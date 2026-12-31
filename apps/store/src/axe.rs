//! Read the verified AXE catalog and request refreshes from the system CLI.
use alloc::format;
use anyos_std::process;
use crate::android;
use crate::apkg::PackageInfo;
use alloc::vec::Vec;
use anyos_std::fs::{self, Read};

/// The list that came with the system, until the first own one is there. An
/// installation always uses the signed catalog.
pub const BUNDLED: &str = "/System/share/store/android.tsv";

pub fn available() -> bool {
    libaxe::bundle::installed() != libaxe::bundle::Presence::Missing
}

pub fn catalog() -> Option<Vec<PackageInfo>> {
    stored(&format!("{}/catalog.tsv", libaxe::store_dir()?)).or_else(|| {
        if available() { stored(BUNDLED) } else { None }
    })
}

fn stored(path: &str) -> Option<Vec<PackageInfo>> {
    let mut stat = [0; 7];
    if fs::lstat(path, &mut stat) != 0
        || stat[0] != 0
        || stat[2] & 1 != 0
        || stat[1] as usize > android::MAX_BYTES
    {
        return None;
    }
    let mut file = fs::File::open(path).ok()?;
    let mut buf = alloc::vec![0; stat[1] as usize];
    let mut rest = &mut buf[..];
    while !rest.is_empty() {
        let n = file.read(rest).ok()?;
        if n == 0 {
            return None;
        }
        rest = rest.get_mut(n..)?;
    }
    if file.read(&mut [0]).ok()? != 0 {
        return None;
    }
    let data = core::str::from_utf8(&buf).ok()?;
    Some(
        android::parse(data)?
            .into_iter()
            .map(|(app, name, version, description, present)| PackageInfo {
                name: name.into(),
                version: version.into(),
                description: description.into(),
                android: Some(app),
                linux: None,
                mac: None,
                windows: None,
            product: None,
                bundle: None,
                present,
                outdated: false,
                category: "android".into(),
                pkg_type: "AXE".into(),
                size: 0,
                size_installed: 0,
                depends: Vec::new(),
                filename: Default::default(),
            })
            .collect(),
    )
}

// The catalog can update while an unrelated package is installing.
// Keep its pipe and progress separate from the install transaction.
pub struct Refresh {
    pub pid: u32,
    pipe: u32,
    decoder: crate::progress::Decoder,
    pub percent: Option<u32>,
}

impl Refresh {
    pub fn drain(&mut self) {
        if self.pipe == 0 { return; }
        let mut buf = [0; 1024];
        for _ in 0..8 {
            let n = anyos_std::ipc::pipe_read(self.pipe, &mut buf) as usize;
            if n == 0 || n > buf.len() { break; }
            self.decoder.records(&buf[..n], |(phase, done, _)| {
                if phase == crate::progress::Phase::Android {
                    self.percent = self.percent.max(Some(done));
                }
            });
        }
    }
}

impl Drop for Refresh {
    fn drop(&mut self) {
        if self.pipe != 0 { anyos_std::ipc::pipe_close(self.pipe); }
    }
}

pub fn refresh(cached: bool) -> Option<Refresh> {
    let args = if cached { "axe catalog-cache" } else { "axe catalog" };
    let pipe = anyos_std::ipc::pipe_create(&format!("store-axe-{}", process::getpid()));
    let pipe = if pipe == u32::MAX { 0 } else { pipe };
    let pid = if pipe == 0 {
        process::spawn("/System/bin/axe", args)
    } else {
        process::spawn_piped("/System/bin/axe", args, pipe)
    };
    (!matches!(pid, 0 | u32::MAX)).then_some(Refresh {
        pid, pipe, decoder: crate::progress::Decoder::new(), percent: None,
    })
}

pub fn confirmed(id: &str, present: bool) -> bool {
    catalog().is_some_and(|rows| {
        rows.iter()
            .any(|pkg| pkg.present && pkg.android.as_ref().is_some_and(|app| app.id == id))
            == present
    })
}
