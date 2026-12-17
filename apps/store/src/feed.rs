//! Fetch metadata in a separate process. The UI can browse the offline
//! catalog and start installations without waiting for DNS or a timeout.
use crate::catalog;
use alloc::{format, string::String};
use anyos_std::{fs, process};

const STORE: &str = "/System/etc/apkg";
const REPOSITORY: &str = "https://raw.githubusercontent.com/brianmayclone/anyos";
const VERSION: &str = env!("ANYOS_VERSION");

fn cache() -> String {
    format!("{STORE}/lxe-v{VERSION}.tsv")
}

fn validated(path: &str) -> Option<String> {
    let mut st = [0; 7];
    if fs::lstat(path, &mut st) != 0
        || st[0] != 0
        || st[2] & 1 != 0
        || st[1] as usize > catalog::MAX_BYTES
    {
        return None;
    }
    let text = fs::read_to_string(path).ok()?;
    catalog::parse(&text)?;
    Some(text)
}

pub fn cached() -> Option<String> {
    validated(&cache())
}

pub struct Fetch {
    tid: u32,
    temp: String,
    tagged: bool,
}

impl Fetch {
    pub fn start() -> Option<Self> {
        let _ = fs::mkdir(STORE);
        let mut job = Self {
            tid: 0,
            temp: format!("{STORE}/.catalog-{}.part", process::getpid()),
            tagged: true,
        };
        job.request(&format!("v{VERSION}")).then_some(job)
    }

    fn request(&mut self, revision: &str) -> bool {
        let _ = fs::unlink(&self.temp);
        let args = format!(
            "wget -q -O {} {REPOSITORY}/{revision}/apps/store/catalog.tsv",
            self.temp
        );
        if args.len() > 255 {
            return false;
        }
        self.tid = process::spawn("/System/bin/wget", &args);
        self.tid != u32::MAX
    }

    pub fn complete(&mut self) -> Option<bool> {
        let code = process::try_waitpid(self.tid);
        if code == process::STILL_RUNNING {
            return None;
        }
        if code == 0 && validated(&self.temp).is_some() {
            let dest = cache();
            let _ = fs::unlink(&dest);
            if fs::rename(&self.temp, &dest) != 0 {
                return Some(false);
            }
            let revision = if self.tagged { VERSION } else { "main" };
            anyos_std::println!(
                "store: loaded compatible LXE catalog from GitHub ({})",
                revision
            );
            return Some(true);
        }
        let _ = fs::unlink(&self.temp);
        // Development builds can precede their release tag. Only a
        // schema-, distribution- and architecture-compatible catalog loads.
        if self.tagged {
            self.tagged = false;
            if self.request("main") {
                return None;
            }
        }
        Some(false)
    }
}
