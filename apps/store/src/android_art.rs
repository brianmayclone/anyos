//! Fetch only visible artwork of Android apps. The AXE index supplies the digests.
use crate::android::{self, Icon};
use alloc::{
    collections::{BTreeMap, BTreeSet},
    format,
    string::String,
    vec::Vec,
};
use anyos_std::{fs, process};

struct Pending {
    pid: u32,
    temp: String,
    dest: String,
    expected: Icon,
}

#[derive(Default)]
pub struct Icons {
    index: BTreeMap<String, Icon>,
    attempted: BTreeSet<String>,
    pending: Vec<Pending>,
    /// Pictures on the current page that still show the placeholder.
    waiting: Vec<(String, libanyui_client::ImageView)>,
    sequence: u32,
    dir: String,
}

fn verified(path: &str, expected: &Icon) -> Option<Vec<u8>> {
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
        || !data.starts_with(b"\x89PNG\r\n\x1a\n")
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

impl Icons {
    pub fn reload(&mut self) {
        self.attempted.clear();
        self.attempted
            .extend(self.pending.iter().map(|p| p.expected.digest.clone()));
        self.index.clear();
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

    /// Show the icon of an app, now or as soon as it has arrived.
    pub fn show(&mut self, id: &str, view: libanyui_client::ImageView) -> bool {
        if let Some(bytes) = self.request(id) {
            view.load_from_bytes(&bytes);
            if view.image_size().0 > 0 {
                return true;
            }
        }
        self.waiting.push((id.into(), view));
        false
    }

    /// The page is about to be replaced.
    pub fn forget(&mut self) {
        self.waiting.clear();
    }

    fn request(&mut self, id: &str) -> Option<Vec<u8>> {
        let expected = self.index.get(id)?;
        let dest = format!("{}/axe-{}.png", self.dir, expected.digest);
        if let Some(data) = verified(&dest, expected) {
            return Some(data);
        }
        if self.pending.len() >= 2 || !self.attempted.insert(expected.digest.clone()) {
            return None;
        }
        self.sequence = self.sequence.wrapping_add(1);
        let temp = format!(
            "{}/.axe-{}-{}.part",
            self.dir,
            process::getpid(),
            self.sequence
        );
        let base = libaxe::source(expected.source)?.base;
        let args = format!("wget -q -O {temp} {base}{}", expected.path);
        if args.len() > 255 {
            return None;
        }
        let _ = fs::unlink(&temp);
        let pid = process::spawn("/System/bin/wget", &args);
        if !matches!(pid, 0 | u32::MAX) {
            self.pending.push(Pending {
                pid,
                temp,
                dest,
                expected: expected.clone(),
            });
        }
        None
    }

    /// Only the pictures change. A new page would swallow a click that is
    /// just being made.
    pub fn poll(&mut self) {
        let before = self.pending.len();
        self.pending.retain(|job| {
            let code = process::try_waitpid(job.pid);
            if code == process::STILL_RUNNING {
                return true;
            }
            if code == 0 && verified(&job.temp, &job.expected).is_some() {
                let _ = fs::rename(&job.temp, &job.dest);
            }
            let _ = fs::unlink(&job.temp);
            false
        });
        if self.pending.len() != before {
            for (id, view) in core::mem::take(&mut self.waiting) {
                self.show(&id, view);
            }
        }
    }
}
