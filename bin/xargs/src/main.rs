#![no_std]
#![no_main]

use anyos_std::format;
use anyos_std::fs;
use anyos_std::process;
use anyos_std::String;
use anyos_std::Vec;

anyos_std::entry!(main);

/// Read all available data from a file descriptor into a Vec<u8>.
/// Resolve a command name via PATH.
fn resolve_command(cmd: &str) -> String {
    if cmd.starts_with('/') || cmd.starts_with("./") {
        return String::from(cmd);
    }
    let mut path_buf = [0u8; 256];
    let len = anyos_std::env::get("PATH", &mut path_buf);
    if len != u32::MAX {
        if let Ok(path_str) = core::str::from_utf8(&path_buf[..len as usize]) {
            let mut stat_buf = [0u32; 7];
            for dir in path_str.split(':') {
                let dir = dir.trim();
                if dir.is_empty() {
                    continue;
                }
                let candidate = format!("{}/{}", dir, cmd);
                if fs::stat(&candidate, &mut stat_buf) == 0 && stat_buf[0] == 0 {
                    return candidate;
                }
            }
        }
    }
    format!("/System/bin/{}", cmd)
}

/// Maximum command line passed to a spawned program (spawn truncates at 256).
const MAX_CMDLINE: usize = 240;

/// Programs take this many file names; `anyos_std::args` drops the others.
const MAX_ITEMS: usize = 32;

/// Builds and runs commands as items arrive (streaming, like real xargs:
/// input of any size is split into as many invocations as needed).
struct Runner<'a> {
    base_cmd: &'a str,
    cmd_path: &'a str,
    fixed_args: &'a [&'a str],
    replace: Option<&'a str>,
    max_args: usize,
    batch: Vec<String>,
    batch_len: usize,
}

impl<'a> Runner<'a> {
    fn fixed_line(&self) -> String {
        let mut full = String::from(self.base_cmd);
        for arg in self.fixed_args {
            full.push(' ');
            full.push_str(arg);
        }
        full
    }

    fn run(&self, full: &str) {
        let tid = process::spawn(self.cmd_path, full);
        if tid != u32::MAX {
            process::waitpid(tid);
        }
    }

    fn flush(&mut self) {
        if self.batch.is_empty() {
            return;
        }
        let mut full = self.fixed_line();
        for item in &self.batch {
            full.push(' ');
            full.push_str(item);
        }
        self.run(&full);
        self.batch.clear();
        self.batch_len = 0;
    }

    fn item(&mut self, item: String) {
        if let Some(repl) = self.replace {
            // -I mode: one run per item, replacing the marker in the args.
            let mut full = String::from(self.base_cmd);
            for arg in self.fixed_args {
                full.push(' ');
                if arg.contains(repl) {
                    full.push_str(&arg.replace(repl, &item));
                } else {
                    full.push_str(arg);
                }
            }
            self.run(&full);
            return;
        }
        let base_len = self.fixed_line().len();
        if !self.batch.is_empty()
            && (base_len + self.batch_len + 1 + item.len() > MAX_CMDLINE
                || self.fixed_args.len() + self.batch.len() >= MAX_ITEMS
                || (self.max_args > 0 && self.batch.len() >= self.max_args))
        {
            self.flush();
        }
        self.batch_len += 1 + item.len();
        self.batch.push(item);
        if self.max_args > 0 && self.batch.len() >= self.max_args {
            self.flush();
        }
    }
}

fn main() {
    let mut args_buf = [0u8; anyos_std::process::ARGS_MAX];
    let args_str = anyos_std::process::args(&mut args_buf);
    let parsed = anyos_std::args::parse(args_str, b"ndIPs");

    if args_str.contains("--help") {
        anyos_std::println!("xargs - Build commands from stdin\n\nUsage: xargs COMMAND [ARGS...]\n\nOptions:\n  -n NUM         Max arguments per command\n  -d DELIM       Input delimiter\n  -I STR         Replace string\n  -P NUM         Max parallel processes\n  -0             Null-delimited input");
        return;
    }

    // Options:
    // -n N  max args per command invocation
    // -d D  delimiter (single char)
    // -I R  replace string (like -I{})
    // -P N  max parallel processes (simplified: we run sequentially)
    // -0    null delimiter (not applicable without binary stdin)

    let max_args = parsed.opt_u32(b'n', 0) as usize; // 0 = unlimited
    let replace_str = parsed.opt(b'I');
    let delimiter = parsed.opt(b'd');

    // The command is the first positional arg (or "echo" by default)
    let base_cmd = if parsed.pos_count > 0 {
        parsed.pos(0).unwrap_or("echo")
    } else {
        "echo"
    };
    // Additional fixed args from positional args
    let mut fixed_args: Vec<&str> = Vec::new();
    for i in 1..parsed.pos_count {
        if let Some(a) = parsed.pos(i) {
            fixed_args.push(a);
        }
    }

    let cmd_path = resolve_command(base_cmd);
    let mut runner = Runner {
        base_cmd,
        cmd_path: &cmd_path,
        fixed_args: &fixed_args,
        replace: replace_str,
        max_args,
        batch: Vec::new(),
        batch_len: 0,
    };

    // Delimiter: -0 (NUL) or -d C (single byte); otherwise whitespace with
    // quote handling. Input is tokenized as it streams in.
    let delim_byte: Option<u8> = if parsed.has(b'0') {
        Some(0)
    } else {
        delimiter.map(|d| d.bytes().next().unwrap_or(b'\n'))
    };

    let mut reader = anyos_std::lines::LineReader::new(0);
    let mut chunk = [0u8; 8192];
    let mut cur: Vec<u8> = Vec::new();
    let mut quote: Option<u8> = None;

    fn emit(runner: &mut Runner, cur: &mut Vec<u8>, trim: bool) {
        let bytes: &[u8] = if trim { cur.trim_ascii() } else { &cur[..] };
        if !bytes.is_empty() {
            runner.item(String::from_utf8_lossy(bytes).into_owned());
        }
        cur.clear();
    }

    loop {
        let n = reader.read_raw(&mut chunk);
        if n == 0 {
            break;
        }
        for &b in &chunk[..n] {
            if let Some(d) = delim_byte {
                if b == d {
                    emit(&mut runner, &mut cur, true);
                } else {
                    cur.push(b);
                }
            } else if let Some(q) = quote {
                if b == q {
                    quote = None;
                    emit(&mut runner, &mut cur, false);
                } else {
                    cur.push(b);
                }
            } else if (b == b'\'' || b == b'"') && cur.is_empty() {
                quote = Some(b);
            } else if b.is_ascii_whitespace() {
                emit(&mut runner, &mut cur, false);
            } else {
                cur.push(b);
            }
        }
    }
    emit(&mut runner, &mut cur, delim_byte.is_some());
    runner.flush();
}
