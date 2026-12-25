//! Where the content goes, and what is told about it.
use alloc::{format, string::String};
use anyos_std::{fs, sys};
use libhttpwire::url::Url;

use crate::files;
use crate::options::{Options, Output};
use crate::Fail;

const STDOUT: u32 = 1;

pub struct Sink {
    /// `None` is the standard output.
    pub path: Option<String>,
    /// Behind what is there already.
    append: bool,
    /// Named with "-o -", so everything may go there.
    any: bool,
    fd: Option<u32>,
    pub written: u64,
}

impl Sink {
    pub fn new(output: Option<&Output>, url: &Url, o: &Options) -> Result<Sink, Fail> {
        let mut path = match output {
            None => None,
            Some(Output::File(path)) if path == "-" => None,
            Some(Output::File(path)) => Some(path.clone()),
            Some(Output::Remote) => {
                Some(url.file_name().ok_or_else(|| Fail::new(23, "The address has no file name"))?.into())
            }
        };
        if let (Some(folder), Some(name)) = (&o.folder, &mut path) {
            *name = format!("{}/{name}", folder.trim_end_matches('/'));
        }
        Ok(Sink { path, append: o.resume.is_some(), any: output.is_some(), fd: None, written: 0 })
    }

    /// Whether a second try can start from the beginning.
    pub fn fresh(&self) -> bool {
        self.written == 0 || (self.path.is_some() && !self.append)
    }

    fn open(&mut self, o: &Options) -> Result<u32, Fail> {
        if let Some(fd) = self.fd {
            return Ok(fd);
        }
        let fd = match &self.path {
            None => STDOUT,
            Some(path) => {
                if o.make_folders {
                    files::make_folders(path);
                }
                let mode = if self.append { fs::O_APPEND } else { fs::O_TRUNC };
                match fs::open(path, fs::O_WRITE | fs::O_CREATE | mode) {
                    u32::MAX => return Err(Fail::new(23, format!("Cannot write to {path}"))),
                    fd => fd,
                }
            }
        };
        self.fd = Some(fd);
        Ok(fd)
    }

    pub fn write(&mut self, data: &[u8], o: &Options) -> Result<(), Fail> {
        if self.path.as_deref() == Some("/dev/null") {
            self.written += data.len() as u64;
            return Ok(());
        }
        let fd = self.open(o)?;
        if fd == STDOUT && !self.any && data.contains(&0) && fs::isatty(STDOUT) == 1 {
            return Err(Fail::new(23, "This is no text and would confuse the terminal. Use -o FILE to save it, or -o - to show it anyway"));
        }
        if !files::write_all(fd, data) {
            return Err(Fail::new(23, "Failed writing the received data"));
        }
        self.written += data.len() as u64;
        Ok(())
    }

    /// An empty answer makes an empty file.
    pub fn finish(&mut self, o: &Options) -> Result<(), Fail> {
        if self.path.as_deref().is_some_and(|p| p != "/dev/null") {
            self.open(o)?;
        }
        Ok(())
    }
}

impl Drop for Sink {
    fn drop(&mut self) {
        if let Some(fd) = self.fd.filter(|fd| *fd != STDOUT) {
            fs::close(fd);
        }
    }
}

fn amount(bytes: u64) -> String {
    let mut unit = 0;
    let mut tenths = bytes.saturating_mul(10);
    while tenths >= 10240 && unit < 4 {
        tenths /= 1024;
        unit += 1;
    }
    let name = ["B", "KB", "MB", "GB", "TB"][unit];
    if unit == 0 { format!("{bytes} B") } else { format!("{}.{} {name}", tenths / 10, tenths % 10) }
}

/// One line that shows how far it is. Only for people, so only in a terminal.
pub struct Progress {
    shown: bool,
    start: u32,
    last: u32,
    total: Option<u64>,
}

impl Progress {
    pub fn new(o: &Options, sink: &Sink, total: Option<u64>) -> Progress {
        let elsewhere = sink.path.is_some() || fs::isatty(STDOUT) != 1;
        let shown = elsewhere && !o.silent && !o.quiet_progress && fs::isatty(2) == 1;
        let now = sys::uptime_ms();
        Progress { shown, start: now, last: now, total }
    }

    pub fn show(&mut self, done: u64, end: bool) {
        let now = sys::uptime_ms();
        if !self.shown || (!end && now.wrapping_sub(self.last) < 200) {
            return;
        }
        self.last = now;
        let time = now.wrapping_sub(self.start).max(1) as u64;
        let speed = amount(done.saturating_mul(1000) / time);
        let part = match self.total.filter(|t| *t != 0) {
            Some(total) => format!("{:3}%  {} of {}", done.min(total) * 100 / total, amount(done), amount(total)),
            None => amount(done),
        };
        let line = format!("\r{part}  {speed}/s\x1b[K{}", if end { "\n" } else { "" });
        fs::write(2, line.as_bytes());
    }
}
