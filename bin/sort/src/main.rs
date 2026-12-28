#![no_std]
#![no_main]

anyos_std::entry!(main);

fn to_lower(b: u8) -> u8 {
    if b >= b'A' && b <= b'Z' {
        b + 32
    } else {
        b
    }
}

use alloc::vec::Vec;
use anyos_std::fs;
use anyos_std::lines::{LineReader, OutBuf};
use core::cmp::Ordering;

/// In-memory run size before spilling a sorted run to a temp file.
const RUN_BYTES: usize = 32 * 1024 * 1024;

#[derive(Clone, Copy)]
struct Mode {
    reverse: bool,
    numeric: bool,
    fold_case: bool,
}

fn parse_leading_int(s: &[u8]) -> i64 {
    let mut i = 0;
    let neg = !s.is_empty() && s[0] == b'-';
    if neg {
        i = 1;
    }
    let mut n: i64 = 0;
    while i < s.len() && s[i].is_ascii_digit() {
        n = n.wrapping_mul(10).wrapping_add((s[i] - b'0') as i64);
        i += 1;
    }
    if neg {
        -n
    } else {
        n
    }
}

fn cmp_lines(a: &[u8], b: &[u8], m: Mode) -> Ordering {
    let ord = if m.numeric {
        parse_leading_int(a).cmp(&parse_leading_int(b))
    } else if m.fold_case {
        let min = a.len().min(b.len());
        let mut r = Ordering::Equal;
        for i in 0..min {
            let (la, lb) = (to_lower(a[i]), to_lower(b[i]));
            if la != lb {
                r = la.cmp(&lb);
                break;
            }
        }
        if r == Ordering::Equal {
            a.len().cmp(&b.len())
        } else {
            r
        }
    } else {
        a.cmp(b)
    };
    if m.reverse {
        ord.reverse()
    } else {
        ord
    }
}

/// Collects lines in one arena and sorts an index over it.
struct Run {
    arena: Vec<u8>,
    idx: Vec<(usize, usize)>,
}

impl Run {
    fn new() -> Self {
        Run { arena: Vec::new(), idx: Vec::new() }
    }
    fn push(&mut self, line: &[u8]) {
        self.idx.push((self.arena.len(), line.len()));
        self.arena.extend_from_slice(line);
    }
    fn bytes(&self) -> usize {
        self.arena.len() + self.idx.len() * core::mem::size_of::<(usize, usize)>()
    }
    fn sort(&mut self, m: Mode) {
        let arena = &self.arena;
        self.idx
            .sort_by(|x, y| cmp_lines(&arena[x.0..x.0 + x.1], &arena[y.0..y.0 + y.1], m));
    }
    fn line(&self, i: usize) -> &[u8] {
        let (o, l) = self.idx[i];
        &self.arena[o..o + l]
    }
    fn clear(&mut self) {
        self.arena.clear();
        self.idx.clear();
    }
}

/// Writes lines to `out`, skipping exact adjacent duplicates with -u.
struct Sink<'a> {
    out: &'a mut OutBuf,
    unique: bool,
    last: Vec<u8>,
    have_last: bool,
}

impl<'a> Sink<'a> {
    fn emit(&mut self, line: &[u8]) {
        if self.unique {
            if self.have_last && self.last == line {
                return;
            }
            self.last.clear();
            self.last.extend_from_slice(line);
            self.have_last = true;
        }
        self.out.write_line(line);
    }
}

/// Only the account itself can read what is kept in between.
fn run_path(n: usize) -> alloc::string::String {
    // Without a protected folder the file cannot be written, and `sort` says so.
    let folder = anyos_std::user_dirs::private_temp().unwrap_or_else(|| "/tmp/unprotected".into());
    anyos_std::format!("{}/sort.{}.{}", folder, anyos_std::process::getpid(), n)
}

/// Spill the sorted run to a temp file (one line per `\n`).
fn spill(run: &Run, path: &str) -> bool {
    let fd = fs::open(path, fs::O_WRITE | fs::O_CREATE | fs::O_TRUNC);
    if fd == u32::MAX {
        return false;
    }
    let mut out = OutBuf::new(fd);
    for i in 0..run.idx.len() {
        out.write_line(run.line(i));
    }
    drop(out);
    fs::close(fd);
    true
}

/// One merge input: a reader plus its current line.
struct Source {
    reader: LineReader,
    fd: u32,
    cur: Vec<u8>,
    live: bool,
}

impl Source {
    fn advance(&mut self) {
        match self.reader.next_line() {
            Some(l) => {
                self.cur.clear();
                self.cur.extend_from_slice(l);
            }
            None => self.live = false,
        }
    }
}

/// k-way merge using a binary min-heap of source indices.
fn merge(paths: &[alloc::string::String], m: Mode, sink: &mut Sink) -> bool {
    let k = paths.len();
    // Share ~8 MiB of read buffers across all runs.
    let cap = (8 * 1024 * 1024 / k.max(1)).clamp(4096, 64 * 1024);
    let mut srcs: Vec<Source> = Vec::new();
    for p in paths {
        let fd = fs::open(p, 0);
        if fd == u32::MAX {
            anyos_std::println!("sort: cannot reopen '{}'", p);
            return false;
        }
        let mut s = Source { reader: LineReader::with_capacity(fd, cap), fd, cur: Vec::new(), live: true };
        s.advance();
        srcs.push(s);
    }
    let mut heap: Vec<usize> = (0..k).filter(|&i| srcs[i].live).collect();
    let less = |srcs: &Vec<Source>, a: usize, b: usize| -> bool {
        cmp_lines(&srcs[a].cur, &srcs[b].cur, m) == Ordering::Less
    };
    fn sift_down(heap: &mut [usize], mut i: usize, srcs: &Vec<Source>, less: &dyn Fn(&Vec<Source>, usize, usize) -> bool) {
        let n = heap.len();
        loop {
            let l = 2 * i + 1;
            let r = l + 1;
            let mut m = i;
            if l < n && less(srcs, heap[l], heap[m]) {
                m = l;
            }
            if r < n && less(srcs, heap[r], heap[m]) {
                m = r;
            }
            if m == i {
                break;
            }
            heap.swap(i, m);
            i = m;
        }
    }
    for i in (0..heap.len() / 2).rev() {
        sift_down(&mut heap, i, &srcs, &less);
    }
    while !heap.is_empty() {
        let top = heap[0];
        sink.emit(&srcs[top].cur);
        srcs[top].advance();
        if !srcs[top].live {
            heap.swap_remove(0);
        }
        if !heap.is_empty() {
            sift_down(&mut heap, 0, &srcs, &less);
        }
    }
    for s in &srcs {
        fs::close(s.fd);
    }
    true
}

fn main() {
    let mut args_buf = [0u8; anyos_std::process::ARGS_MAX];
    let raw = anyos_std::process::args(&mut args_buf);
    let args = anyos_std::args::parse(raw, b"");

    if raw.contains("--help") {
        anyos_std::println!("sort - Sort lines of text\n\nUsage: sort [FILE]\n\nOptions:\n  -r             Reverse sort order\n  -n             Numeric sort\n  -u             Remove duplicate lines\n  -f             Case-insensitive sort\n\nInputs larger than memory are sorted with temporary files in /tmp.");
        return;
    }

    let mode = Mode {
        reverse: args.has(b'r'),
        numeric: args.has(b'n'),
        fold_case: args.has(b'f'),
    };
    let unique = args.has(b'u');

    let fd = if args.pos_count > 0 {
        let path = args.positional[0];
        let f = fs::open(path, 0);
        if f == u32::MAX {
            anyos_std::println!("sort: cannot open '{}'", path);
            return;
        }
        f
    } else {
        0 // stdin
    };

    let mut reader = LineReader::new(fd);
    let mut run = Run::new();
    let mut run_files: Vec<alloc::string::String> = Vec::new();

    // Phase 1: read, sort in-memory runs, spill full runs to /tmp.
    while let Some(line) = reader.next_line() {
        run.push(line);
        if run.bytes() >= RUN_BYTES {
            run.sort(mode);
            let path = run_path(run_files.len());
            if !spill(&run, &path) {
                anyos_std::println!("sort: cannot write temporary file '{}'", path);
                for p in &run_files {
                    fs::unlink(p);
                }
                return;
            }
            run_files.push(path);
            run.clear();
        }
    }
    drop(reader);
    if fd != 0 {
        fs::close(fd);
    }
    run.sort(mode);

    // Phase 2: output (directly if it all fit in memory, else merge runs).
    let mut out = OutBuf::new(1);
    let mut sink = Sink { out: &mut out, unique, last: Vec::new(), have_last: false };
    if run_files.is_empty() {
        for i in 0..run.idx.len() {
            sink.emit(run.line(i));
        }
    } else {
        if !run.idx.is_empty() {
            let path = run_path(run_files.len());
            if spill(&run, &path) {
                run_files.push(path);
            }
            run.clear();
        }
        merge(&run_files, mode, &mut sink);
        for p in &run_files {
            fs::unlink(p);
        }
    }
}
