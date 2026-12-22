//! Download each catalog independently. Only validated data reaches disk.
use crate::{catalog, source};
use alloc::{format, string::String, vec::Vec};
use anyos_std::{fs, ipc, process};

/// Folder for downloaded lists and icons. System folders belong to
/// administrators, so everyone else gets an own copy.
pub(crate) fn store() -> String {
    let mut home = [0; 256];
    let n = anyos_std::env::get("HOME", &mut home) as usize;
    match core::str::from_utf8(home.get(..n).unwrap_or(&[])) {
        Ok(home) if process::getuid() != 0 && home.starts_with("/Users/") => {
            format!("{}/.cache/store", home.trim_end_matches('/'))
        }
        _ => "/System/etc/apkg".into(),
    }
}
const CONFIG: &str = "/System/etc/apkg/store-mirror.conf";
const VERSION: &str = env!("ANYOS_VERSION");

pub(crate) fn read(path: &str, limit: usize) -> Option<String> {
    let mut st = [0; 7];
    if fs::lstat(path, &mut st) != 0 || st[0] != 0 || st[2] & 1 != 0 || st[1] as usize > limit {
        return None;
    }
    let bytes = fs::read_to_vec(path).ok()?;
    if bytes.len() != st[1] as usize {
        return None;
    }
    String::from_utf8(bytes).ok()
}

#[derive(Clone, Copy)]
enum List {
    Tested,
    Debian,
}

impl List {
    fn file(self) -> &'static str {
        match self {
            Self::Tested => "catalog.tsv",
            Self::Debian => "debian.tsv",
        }
    }
    fn cache(self) -> String {
        let key = match self {
            Self::Tested => "lxe",
            Self::Debian => "debian",
        };
        format!("{}/{key}-v{VERSION}.tsv", store())
    }
    fn valid(self, text: &str) -> bool {
        match self {
            Self::Tested => catalog::parse(text).is_some(),
            Self::Debian => catalog::valid_debian(text),
        }
    }
    fn bundled(self) -> Option<String> {
        read(
            &format!("/System/share/store/{}", self.file()),
            catalog::MAX_BYTES,
        )
        .filter(|s| self.valid(s))
    }
    fn cached(self) -> Option<String> {
        let dest = self.cache();
        read(&dest, catalog::MAX_BYTES)
            .filter(|s| self.valid(s))
            .or_else(|| read(&format!("{dest}.bak"), catalog::MAX_BYTES).filter(|s| self.valid(s)))
    }

    fn publish(self, bytes: &[u8]) -> bool {
        let Ok(text) = core::str::from_utf8(bytes) else {
            return false;
        };
        if !self.valid(text) {
            return false;
        }
        let dest = self.cache();
        let temp = format!("{dest}.{}.part", process::getpid());
        let backup = format!("{dest}.bak");
        let _ = fs::unlink(&temp);
        if fs::write_bytes(&temp, bytes).is_err()
            || read(&temp, catalog::MAX_BYTES).as_deref() != Some(text)
        {
            let _ = fs::unlink(&temp);
            return false;
        }
        // Some anyOS filesystems cannot rename over an existing entry.
        // Leave the previous valid copy readable even across a power loss.
        if read(&dest, catalog::MAX_BYTES).is_some_and(|s| self.valid(&s)) {
            let _ = fs::unlink(&backup);
            if fs::rename(&dest, &backup) != 0 {
                let _ = fs::unlink(&temp);
                return false;
            }
        } else {
            let _ = fs::unlink(&dest);
        }
        if fs::rename(&temp, &dest) != 0 {
            let _ = fs::unlink(&temp);
            return false;
        }
        true
    }
}

pub fn load() -> (Vec<catalog::Entry>, String) {
    let known = catalog::merge(
        &List::Tested.bundled().unwrap_or_default(),
        List::Tested.cached().as_deref(),
    );
    let index = List::Debian
        .cached()
        .or_else(|| List::Debian.bundled())
        .unwrap_or_default();
    (known, index)
}

pub struct Fetch {
    list: List,
    tid: u32,
    pipe: u32,
    fallback: Option<String>,
    data: Vec<u8>,
    rejected: bool,
}

pub fn start() -> Vec<Fetch> {
    let folder = store();
    if let Some((parent, _)) = folder.rsplit_once('/') {
        let _ = fs::mkdir(parent);
    }
    let _ = fs::mkdir(&folder);
    let config = if fs::lstat(CONFIG, &mut [0; 7]) == 0 {
        let Some(config) = read(CONFIG, 4096) else {
            return Vec::new();
        };
        config
    } else {
        String::new()
    };
    let Some(source) = source::source(&config) else {
        return Vec::new();
    };
    [List::Tested, List::Debian]
        .into_iter()
        .filter_map(|list| {
            let url = source.url(VERSION, list.file(), false)?;
            Fetch::request(list, &url, source.url(VERSION, list.file(), true))
        })
        .collect()
}

impl Drop for Fetch {
    fn drop(&mut self) {
        ipc::pipe_close(self.pipe);
    }
}

impl Fetch {
    fn request(list: List, url: &str, fallback: Option<String>) -> Option<Self> {
        // Keep oversized responses out of the filesystem. The kernel pipe
        // is bounded, and the reader rejects anything beyond MAX_BYTES.
        let args = format!("wget -q -O - {url}");
        if args.len() > 255 {
            return None;
        }
        let pipe = ipc::pipe_create(&format!("store-{}-{}", process::getpid(), list.file()));
        if pipe == 0 || pipe == u32::MAX {
            return None;
        }
        let tid = process::spawn_piped("/System/bin/wget", &args, pipe);
        if tid == u32::MAX {
            ipc::pipe_close(pipe);
            return None;
        }
        Some(Self {
            list,
            tid,
            pipe,
            fallback,
            data: Vec::new(),
            rejected: false,
        })
    }

    pub fn complete(&mut self) -> Option<bool> {
        let code = process::try_waitpid(self.tid);
        let mut buf = [0; 4096];
        while !self.rejected {
            let n = ipc::pipe_read(self.pipe, &mut buf) as usize;
            if n == 0 {
                break;
            }
            if n > buf.len() || self.data.len() + n > catalog::MAX_BYTES {
                if code == process::STILL_RUNNING {
                    process::kill(self.tid);
                }
                self.rejected = true;
                break;
            }
            self.data.extend_from_slice(&buf[..n]);
        }
        if code == process::STILL_RUNNING {
            return None;
        }
        if code == 0 && !self.rejected && self.list.publish(&self.data) {
            return Some(true);
        }
        if let Some(job) = self
            .fallback
            .take()
            .and_then(|url| Self::request(self.list, &url, None))
        {
            *self = job;
            return None;
        }
        Some(false)
    }
}
