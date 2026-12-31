//! Original icons from their official sources, only those that are visible.
//! The AXE index names the ones of Android apps. `vendor-icons.tsv` lists those
//! that vendors publish. Nothing of them is part of the system.
use crate::android::{self, Icon};
use crate::progress::Retry;
use crate::vendor::vendor;
use alloc::{
    collections::{BTreeMap, BTreeSet},
    format,
    string::String,
    vec::Vec,
};
use anyos_std::{fs, process};

/// One picture: where it comes from, where it is kept and what it must be.
#[derive(Clone)]
struct Remote {
    url: String,
    dest: String,
    digest: String,
    size: u32,
}

struct Pending {
    pid: u32,
    temp: String,
    expected: Remote,
}

#[derive(Default)]
pub struct Originals {
    index: BTreeMap<String, Icon>,
    /// Shortcuts of the installed Android apps, by package.
    installed: BTreeMap<String, String>,
    attempted: BTreeSet<String>,
    /// Digests whose download broke off, for example without a network.
    failed: Vec<String>,
    retry: Retry,
    pending: Vec<Pending>,
    /// Pictures on the current page that still show the placeholder.
    waiting: Vec<(String, libanyui_client::ImageView, u32)>,
    sequence: u32,
    dir: String,
}

fn verified(path: &str, expected: &Remote) -> Option<Vec<u8>> {
    let mut stat = [0; 7];
    if fs::lstat(path, &mut stat) != 0
        || stat[0] != 0
        || stat[2] & 1 != 0
        || stat[1] != expected.size
    {
        return None;
    }
    let data = fs::read_to_vec(path).ok()?;
    if data.len() != expected.size as usize
        || ![&b"\x89PNG\r\n\x1a\n"[..], b"\xff\xd8\xff", b"\0\0\x01\0", b"RIFF"].iter().any(|kind| data.starts_with(kind))
        || !crate::sha256_matches(&data, &expected.digest)
    {
        return None;
    }
    let info = libimage_client::probe(&data)?;
    if info.width > 1024 || info.height > 1024 || info.scratch_needed > 16 * 1024 * 1024 {
        return None;
    }
    Some(data)
}

/// Comes with the list in `axe::BUNDLED`.
const BUNDLED: &str = "/System/share/store/android-icons.tsv";

/// AXE asks each app for its icon and keeps it in the shortcut.
fn shortcuts() -> BTreeMap<String, String> {
    let mut found = BTreeMap::new();
    let Some(store) = libaxe::store_dir() else { return found };
    let root = match store.strip_suffix("/.axe-store") {
        Some(home) => format!("{home}/Applications"),
        None => "/System/axe/Applications".into(),
    };
    for item in fs::read_dir(&root).into_iter().flatten() {
        let path = format!("{root}/{}", item.name);
        if !item.is_dir() || item.is_symlink || !item.name.ends_with(".app") || path.len() > 230 {
            continue;
        }
        let info = crate::feed::read(&format!("{path}/Info.conf"), 16 << 10).unwrap_or_default();
        if let Some(id) = info.lines().find_map(|line| line.strip_prefix("axe_package=")) {
            found.insert(id.into(), format!("{path}/Icon.ico"));
        }
    }
    found
}

impl Originals {
    pub fn reload(&mut self) {
        self.attempted.clear();
        self.failed.clear();
        self.attempted
            .extend(self.pending.iter().map(|p| p.expected.digest.clone()));
        self.index.clear();
        self.installed = shortcuts();
        let Some(dir) = libaxe::store_dir() else {
            return;
        };
        self.dir = dir;
        if let Some(data) = crate::feed::read(&format!("{}/icons.tsv", self.dir), android::MAX_BYTES)
            .or_else(|| crate::feed::read(BUNDLED, android::MAX_BYTES))
        {
            for (id, icon) in data.lines().filter_map(android::icon).take(20000) {
                self.index.insert(id.into(), icon);
            }
        }
    }

    /// Whether an original icon of this program is listed.
    pub fn knows(&self, id: &str) -> bool {
        self.index.contains_key(id) || vendor(id).is_some()
    }

    fn find(&self, id: &str) -> Option<Remote> {
        if let Some(icon) = self.index.get(id) {
            return Some(Remote {
                url: format!("{}{}", libaxe::source(icon.source)?.base, icon.path),
                dest: format!("{}/axe-{}.png", self.dir, icon.digest),
                digest: icon.digest.clone(),
                size: icon.size,
            });
        }
        let (size, digest, url) = vendor(id)?;
        Some(Remote {
            url: url.into(),
            dest: format!("{}/icon-{digest}", crate::feed::store()),
            digest: digest.into(),
            size,
        })
    }

    /// Show the icon of an app, now or as soon as it has arrived.
    pub fn show(&mut self, id: &str, view: libanyui_client::ImageView, size: u32) -> bool {
        if let Some(path) = self.installed.get(id) {
            view.load_ico(path, size);
            if view.image_size().0 > 0 {
                return true;
            }
        }
        if let Some(bytes) = self.request(id) {
            // Such a file holds several sizes. Take the one that fits.
            match self.find(id).filter(|_| bytes.starts_with(b"\0\0\x01\0")) {
                Some(kept) => view.load_ico(&kept.dest, size),
                None => view.load_from_bytes(&bytes),
            }
            if view.image_size().0 > 0 {
                return true;
            }
        }
        self.waiting.push((id.into(), view, size));
        false
    }

    /// The page is about to be replaced.
    pub fn forget(&mut self) {
        self.waiting.clear();
    }

    fn request(&mut self, id: &str) -> Option<Vec<u8>> {
        let expected = self.find(id)?;
        if let Some(data) = verified(&expected.dest, &expected) {
            return Some(data);
        }
        if self.pending.len() >= 2 || !self.attempted.insert(expected.digest.clone()) {
            return None;
        }
        if !crate::connected() {
            self.retry.offline();
            self.failed.push(expected.digest);
            return None;
        }
        self.sequence = self.sequence.wrapping_add(1);
        let folder = expected.dest.rsplit_once('/')?.0;
        let temp = format!("{folder}/.icon-{}-{}.part", process::getpid(), self.sequence);
        let args = format!("wget -q -O {temp} {}", expected.url);
        if args.len() >= process::ARGS_MAX {
            return None;
        }
        let _ = fs::unlink(&temp);
        let pid = process::spawn("/System/bin/wget", &args);
        if matches!(pid, 0 | u32::MAX) {
            // No child will report this failure to poll().
            self.failed.push(expected.digest);
        } else {
            self.pending.push(Pending { pid, temp, expected });
        }
        None
    }

    /// Only the pictures change. A new page would swallow a click that is
    /// just being made.
    pub fn poll(&mut self) {
        let before = self.pending.len();
        let failed = &mut self.failed;
        self.pending.retain(|job| {
            let code = process::try_waitpid(job.pid);
            if code == process::STILL_RUNNING {
                return true;
            }
            if code != 0 {
                failed.push(job.expected.digest.clone());
            } else if verified(&job.temp, &job.expected).is_some() {
                let _ = fs::rename(&job.temp, &job.expected.dest);
            }
            let _ = fs::unlink(&job.temp);
            false
        });
        let mut again = false;
        if !self.failed.is_empty() && self.retry.due(crate::connected(), anyos_std::sys::uptime_ms()) {
            for digest in self.failed.drain(..) {
                self.attempted.remove(&digest);
            }
            again = true;
        }
        if again || self.pending.len() != before {
            for (id, view, size) in core::mem::take(&mut self.waiting) {
                self.show(&id, view, size);
            }
        }
    }
}
