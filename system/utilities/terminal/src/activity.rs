//! Metadata belonging to one foreground process, never to the selected tab.
//! Host tests: rustc --edition 2021 --test activity.rs
extern crate alloc;
use alloc::{string::String, vec::Vec};

#[cfg(test)]
#[path = "../../../../libs/stdlib/src/dock.rs"]
mod dock;
#[cfg(not(test))]
use anyos_std::dock;
use dock::Progress;

pub fn caption(label: &str) -> String {
    label
        .trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(96)
        .map(|c| if c == '|' { '│' } else { c })
        .collect()
}

pub fn program(command: &str) -> &str {
    let cmd = command.trim_start();
    let token = if let Some(q @ ('"' | '\'')) = cmd.chars().next() {
        cmd[1..].split(q).next().unwrap_or("")
    } else {
        cmd.split_ascii_whitespace().next().unwrap_or("")
    };
    token.rsplit(['/', '\\']).next().unwrap_or("")
}

// Preserve explicit user options. Only opt into machine output for native
// interactive package installs, never redirected commands or wrapper scripts.
pub fn lxe_args(path: &str, args: &str) -> Option<String> {
    if path != "/System/bin/lxe" || args.len() + " --progress".len() > 255 {
        return None;
    }
    let (exe, rest) = args.split_once(' ')?;
    let mut tokens = rest
        .split_ascii_whitespace()
        .skip_while(|s| matches!(*s, "-v" | "--verbose"));
    if !matches!(tokens.next(), Some("apt" | "pkg"))
        || tokens.find(|s| !s.starts_with('-')) != Some("install")
    {
        return None;
    }
    Some(alloc::format!("{exe} --progress {rest}"))
}

fn percent(line: &[u8]) -> Option<u32> {
    let mut end = line.len();
    while end != 0 && line[end - 1] == b' ' {
        end -= 1;
    }
    let mut start = end;
    while start != 0 && (line[start - 1].is_ascii_digit() || matches!(line[start - 1], b'.' | b','))
    {
        start -= 1;
    }
    if start == end
        || (start > 0
            && !matches!(
                line[start - 1],
                b' ' | b'\t' | b':' | b'=' | b'[' | b'(' | b'>'
            ))
    {
        return None;
    }
    let mut parts = line[start..end].split(|b| matches!(b, b'.' | b','));
    let whole = parts.next()?;
    if whole.len() > 3 {
        return None;
    }
    let n: u32 = core::str::from_utf8(whole).ok()?.parse().ok()?;
    let fraction = parts.next().unwrap_or(b"0");
    if parts.next().is_some()
        || !fraction.iter().all(u8::is_ascii_digit)
        || n > 100
        || (n == 100 && fraction.iter().any(|&b| b != b'0'))
    {
        return None;
    }
    Some(n * 10 + u32::from(*fraction.first()? - b'0'))
}

fn lxe_progress(line: &[u8]) -> Option<Progress> {
    let mut fields = core::str::from_utf8(line)
        .ok()?
        .strip_prefix("LXE-PROGRESS ")?
        .split_ascii_whitespace();
    let phase = fields.next()?;
    let done = fields.next()?.parse::<u32>().ok()?;
    let total = fields.next()?.parse::<u32>().ok()?;
    if fields.next().is_some() || done > total {
        return None;
    }
    match phase {
        "finish" => Some(Progress::Hidden),
        "resolve" => Some(Progress::Busy),
        "fetch" | "download" | "unpack" if total > 0 => {
            Some(Progress::Normal((done as u64 * 1000 / total as u64) as u32))
        }
        _ => None,
    }
}

pub struct Activity {
    pub tid: u32,
    pub program: String,
    pub title: String,
    line: Vec<u8>,
    overwrite: bool,
    known: bool,
    explicit: bool,
    progress: Progress,
    published: Progress,
    pane: u32,
    failed_at: Option<u32>,
}

impl Activity {
    pub fn new() -> Self {
        Self {
            tid: 0,
            program: String::new(),
            title: String::new(),
            line: Vec::new(),
            overwrite: false,
            known: false,
            explicit: false,
            progress: Progress::Hidden,
            published: Progress::Hidden,
            pane: 0,
            failed_at: None,
        }
    }

    pub fn start(&mut self, tid: u32, command: &str) {
        if self.tid == tid {
            return;
        }
        self.tid = tid;
        self.title.clear();
        self.program = caption(program(command));
        self.known = matches!(
            self.program.as_str(),
            "wget" | "curl" | "wxe" | "lxe" | "apt" | "apt-get" | "apkg" | "ami"
        );
        self.overwrite = false;
        self.explicit = false;
        self.line.clear();
        self.progress = Progress::Hidden;
        self.failed_at = None;
    }

    pub fn osc(&mut self, code: u32, data: &[u8]) {
        if self.tid == 0 {
            return;
        }
        let Ok(text) = core::str::from_utf8(data) else {
            return;
        };
        if code <= 2 {
            self.title = caption(text);
        } else if code == 9 {
            let Some(payload) = text.strip_prefix("4;") else {
                return;
            };
            let (kind, pct) = payload.split_once(';').unwrap_or((payload, ""));
            let Some(n) = (if pct.is_empty() {
                Some(0)
            } else {
                pct.parse::<u32>().ok()
            })
            .filter(|&n| n <= 100) else {
                return;
            };
            self.progress = match kind {
                "0" => Progress::Hidden,
                "1" => Progress::Normal(n * 10),
                "2" => Progress::Error(n * 10),
                "3" => Progress::Busy,
                "4" => Progress::Paused(n * 10),
                _ => return,
            };
            self.explicit = kind != "0";
        }
    }

    pub fn record(&mut self, line: &[u8]) -> bool {
        if let Some(value) = lxe_progress(line) {
            self.progress = value;
            true
        } else {
            false
        }
    }

    // Consume characters after the terminal's own ANSI decoder. Percentages can
    // straddle multiple reads and be interleaved with SGR color sequences.
    pub fn visible(&mut self, ch: char) {
        if self.tid == 0 || self.explicit {
            return;
        }
        match ch {
            '\r' | '\n' => {
                if self.line.starts_with(b"LXE-PROGRESS ") {
                    if let Some(value) = lxe_progress(&self.line) {
                        self.progress = value;
                    }
                }
                self.line.clear();
                self.overwrite = ch == '\r';
            }
            '\x08' => {
                self.line.pop();
            }
            '%' => {
                let plain = self
                    .line
                    .iter()
                    .copied()
                    .all(|b| b.is_ascii_digit() || matches!(b, b' ' | b'.' | b','));
                if self.known
                    || self.overwrite
                    || plain
                    || self.line.split(|b| !b.is_ascii_alphabetic()).any(|word| {
                        [
                            b"download".as_slice(),
                            b"downloading",
                            b"progress",
                            b"fetching",
                            b"installing",
                        ]
                        .iter()
                        .any(|k| word.eq_ignore_ascii_case(k))
                    })
                {
                    if let Some(n) = percent(&self.line) {
                        self.progress = Progress::Normal(n);
                    }
                }
                self.line.clear();
            }
            c if !c.is_control() || c == '\t' => {
                if self.line.len() == 256 {
                    self.line.drain(..128);
                }
                self.line.push(if c.is_ascii() { c as u8 } else { b' ' });
                if self.overwrite
                    && self.known
                    && (self.line.ends_with(b"[<=>") || self.line.ends_with(b" received"))
                {
                    self.progress = Progress::Busy;
                }
            }
            _ => {}
        }
    }

    pub fn finish(&mut self, failed: bool, now: u32) {
        self.tid = 0;
        self.title.clear();
        self.program.clear();
        if failed && self.progress != Progress::Hidden {
            self.progress = Progress::Error(self.progress.parts().1);
            self.failed_at = Some(now);
        } else {
            self.progress = Progress::Hidden;
            self.failed_at = None;
        }
    }

    pub fn publish(&mut self, pane: u32, now: u32) {
        if self.failed_at.is_some_and(|t| now.wrapping_sub(t) >= 1500) {
            self.progress = Progress::Hidden;
            self.failed_at = None;
        }
        self.pane = pane;
        if self.progress != self.published && dock::set_progress(pane, self.progress) {
            self.published = self.progress;
        }
    }
}

impl Drop for Activity {
    fn drop(&mut self) {
        if self.published != Progress::Hidden {
            dock::set_progress(self.pane, Progress::Hidden);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn visible(job: &mut Activity, text: &str) {
        for c in text.chars() {
            job.visible(c);
        }
    }

    #[test]
    fn only_program_and_plain_title() {
        assert_eq!(program("/System/bin/wget https://example.invalid"), "wget");
        assert_eq!(program("\"/Apps/Long Name\" --arg"), "Long Name");
        assert_eq!(program(r#"C:\Tools\Check.exe x"#), "Check.exe");
        assert_eq!(caption("  A|B\nC  "), "A│BC");
    }

    #[test]
    fn wget_and_wxe_chunks() {
        let mut job = Activity::new();
        job.start(1, "wget file");
        visible(&mut job, "\rdata             4");
        visible(&mut job, "2%[========>     ]");
        assert_eq!(job.progress, Progress::Normal(420));
        visible(&mut job, "\rx        [<=>    ]");
        assert_eq!(job.progress, Progress::Busy);
        job.start(2, "wxe bootstrap");
        visible(&mut job, "\r  79% 4MB/5MB");
        assert_eq!(job.progress, Progress::Normal(790));
        visible(&mut job, "\r  6MB received");
        assert_eq!(job.progress, Progress::Busy);
    }

    #[test]
    fn ignores_regular_log_and_invalid_data() {
        let mut job = Activity::new();
        job.start(1, "check");
        visible(&mut job, "Tax 21%\nurl/a%20b\n-7%\n101%\n100.2%\n");
        assert_eq!(job.progress, Progress::Hidden);
        visible(&mut job, "Downloading 35.");
        visible(&mut job, "7%\n");
        assert_eq!(job.progress, Progress::Normal(357));
        visible(&mut job, "\r 56,9 %");
        assert_eq!(job.progress, Progress::Normal(569));
    }

    #[test]
    fn lxe_and_scope() {
        assert_eq!(
            lxe_args("/System/bin/lxe", "lxe apt -y install make").as_deref(),
            Some("lxe --progress apt -y install make")
        );
        assert!(lxe_args("/System/bin/lxe", "lxe --progress apt install make").is_none());
        assert!(lxe_args("/System/bin/lxe", "lxe run apt install make").is_none());
        assert!(lxe_args("/tmp/lxe", "lxe apt install make").is_none());
        let mut job = Activity::new();
        job.start(1, "lxe");
        visible(&mut job, "LXE-PROGRESS resolve 0 0\n");
        assert_eq!(job.progress, Progress::Busy);
        visible(&mut job, "LXE-PROGRESS fetch 8 ");
        visible(&mut job, "32\r\n");
        assert_eq!(job.progress, Progress::Normal(250));
        assert!(job.record(b"LXE-PROGRESS unpack 23 25\n"));
        assert_eq!(job.progress, Progress::Normal(920));
        assert!(!job.record(b"LXE-PROGRESS broken 0 0\n"));
        assert!(job.record(b"LXE-PROGRESS finish 0 0\n"));
        assert_eq!(job.progress, Progress::Hidden);
    }

    #[test]
    fn jobs_are_independent_and_expire_on_error() {
        let (mut one, mut two) = (Activity::new(), Activity::new());
        one.start(4, "wget");
        two.start(3, "check");
        one.osc(2, b"demo|one");
        assert_eq!(one.title, "demo│one");
        assert!(two.title.is_empty());
        one.osc(9, b"4;1;57");
        visible(&mut one, "\r 2%");
        assert_eq!(one.progress, Progress::Normal(570));
        two.osc(9, b"4;4;71");
        assert_eq!(two.progress, Progress::Paused(710));
        one.finish(false, 0);
        assert!(one.title.is_empty() && one.program.is_empty());
        assert_eq!(one.progress, Progress::Hidden);
        two.finish(true, u32::MAX - 300);
        assert_eq!(two.progress, Progress::Error(710));
        two.publish(4, 1200);
        assert_eq!(two.progress, Progress::Hidden);
    }
}
