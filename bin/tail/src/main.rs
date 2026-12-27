#![no_std]
#![no_main]

anyos_std::entry!(main);

use anyos_std::fs;

/// Copy everything from the current position of `fd` to stdout.
fn copy_to_stdout(fd: u32) -> u64 {
    let mut out = anyos_std::lines::OutBuf::new(1);
    let mut buf = [0u8; 16384];
    let mut total: u64 = 0;
    loop {
        let n = fs::read(fd, &mut buf);
        if n == 0 || n == u32::MAX {
            break;
        }
        out.write(&buf[..n as usize]);
        total += n as u64;
    }
    total
}

/// Read exactly `buf.len()` bytes (or until EOF). Returns bytes read.
fn read_full(fd: u32, buf: &mut [u8]) -> usize {
    let mut got = 0;
    while got < buf.len() {
        let n = fs::read(fd, &mut buf[got..]);
        if n == 0 || n == u32::MAX {
            break;
        }
        got += n as usize;
    }
    got
}

/// Offset where the last `n` lines of a seekable file start. Scans backwards
/// in chunks, so a multi-GB file costs only a few reads.
fn find_tail_start(fd: u32, size: u64, n: u32) -> u64 {
    if n == 0 || size == 0 {
        return size;
    }
    let mut need = n as u64;
    let mut pos = size;
    let mut buf = anyos_std::vec![0u8; 64 * 1024];
    while pos > 0 {
        let step = pos.min(buf.len() as u64) as usize;
        pos -= step as u64;
        if fs::lseek64(fd, pos as i64, fs::SEEK_SET).is_none() {
            return 0;
        }
        let got = read_full(fd, &mut buf[..step]);
        for i in (0..got).rev() {
            if buf[i] == b'\n' {
                // A newline ending the file does not start a new line.
                if pos + i as u64 + 1 == size {
                    continue;
                }
                need -= 1;
                if need == 0 {
                    return pos + i as u64 + 1;
                }
            }
        }
    }
    0
}

fn parse_num(s: &str) -> u32 {
    let mut n: u32 = 0;
    for &b in s.as_bytes() {
        if b >= b'0' && b <= b'9' {
            n = n * 10 + (b - b'0') as u32;
        }
    }
    n
}

fn main() -> u32 {
    let mut args_buf = [0u8; anyos_std::process::ARGS_MAX];
    let raw = anyos_std::process::args(&mut args_buf);
    let args = anyos_std::args::parse(raw, b"nc");

    if raw.contains("--help") {
        anyos_std::println!("tail - Print last lines of files\n\nUsage: tail [FILE]\n\nOptions:\n  -n NUM, -NUM   Number of lines (default: 10)\n  -c NUM         Number of bytes\n  -f             Follow file growth");
        return 0;
    }

    let max_lines = args.opt_u32(b'n', args.number().unwrap_or(10));
    let byte_mode = args.opt(b'c');
    let follow = args.has(b'f');

    // -f only works with a file, not stdin
    let path_str = if args.pos_count > 0 {
        args.positional[0]
    } else {
        ""
    };

    let fd = if !path_str.is_empty() {
        let f = fs::open(path_str, 0);
        if f == u32::MAX {
            anyos_std::eprintln!("tail: cannot open '{}'", path_str);
            return 1;
        }
        f
    } else {
        0 // stdin
    };

    let byte_count: Option<u64> = byte_mode.map(|c| {
        let v = parse_num(c) as u64;
        if v == 0 {
            512
        } else {
            v
        }
    });

    // Position in the file where reading ended (for -f).
    let mut offset: u64 = 0;

    let seek_size = if fd != 0 {
        fs::lseek64(fd, 0, fs::SEEK_END)
    } else {
        None
    };

    if let Some(size) = seek_size {
        // Seekable file: jump straight to the tail, never read the rest.
        let start = match byte_count {
            Some(n) => size.saturating_sub(n),
            None => find_tail_start(fd, size, max_lines),
        };
        fs::lseek64(fd, start as i64, fs::SEEK_SET);
        copy_to_stdout(fd);
        offset = size;
    } else {
        // Pipe / stdin: stream through, keeping only the last N lines (or
        // bytes) in memory.
        let mut out = anyos_std::lines::OutBuf::new(1);
        if let Some(n) = byte_count {
            let mut ring: alloc::collections::VecDeque<u8> = alloc::collections::VecDeque::new();
            let mut reader = anyos_std::lines::LineReader::new(fd);
            let mut chunk = [0u8; 16384];
            loop {
                let got = reader.read_raw(&mut chunk);
                if got == 0 {
                    break;
                }
                ring.extend(&chunk[..got]);
                while ring.len() as u64 > n {
                    ring.pop_front();
                }
            }
            let (a, b) = ring.as_slices();
            out.write(a);
            out.write(b);
        } else {
            let mut ring: alloc::collections::VecDeque<anyos_std::Vec<u8>> =
                alloc::collections::VecDeque::new();
            let mut reader = anyos_std::lines::LineReader::new(fd);
            while let Some(line) = reader.next_line() {
                if max_lines == 0 {
                    continue;
                }
                let mut slot = if ring.len() >= max_lines as usize {
                    ring.pop_front().unwrap_or_default()
                } else {
                    anyos_std::Vec::new()
                };
                slot.clear();
                slot.extend_from_slice(line);
                ring.push_back(slot);
            }
            for l in &ring {
                out.write_line(l);
            }
        }
        drop(out);
    }

    if !follow || fd == 0 {
        if fd != 0 {
            fs::close(fd);
        }
        return 0;
    }

    // -f mode: close and reopen the file each poll cycle so we always
    // get the current inode content (handles log rotation too).
    // We remember the byte offset where we left off.

    // Close the fd we used for initial read; we'll reopen each iteration.
    if fd != 0 {
        fs::close(fd);
    }

    let mut read_buf = [0u8; 4096];
    loop {
        anyos_std::process::sleep(250);

        let follow_fd = fs::open(path_str, 0);
        if follow_fd == u32::MAX {
            // File temporarily unavailable (rotation?), wait
            continue;
        }

        // Check current file size via seek to end
        let file_size = match fs::lseek64(follow_fd, 0, fs::SEEK_END) {
            Some(sz) => sz,
            None => {
                fs::close(follow_fd);
                continue;
            }
        };

        if file_size < offset {
            // File was truncated or rotated — restart from beginning
            offset = 0;
        }

        if file_size > offset {
            // Seek to where we left off
            fs::lseek64(follow_fd, offset as i64, fs::SEEK_SET);

            // Read and print all new data
            loop {
                let n = fs::read(follow_fd, &mut read_buf);
                if n == 0 || n == u32::MAX {
                    break;
                }
                let n = n as usize;
                if let Ok(s) = core::str::from_utf8(&read_buf[..n]) {
                    anyos_std::print!("{}", s);
                }
                offset += n as u64;
            }
        }

        fs::close(follow_fd);
    }
}
