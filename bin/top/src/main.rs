#![no_std]
#![no_main]

anyos_std::entry!(main);

const MAX_TASKS: usize = 1024;
const THREAD_ENTRY_SIZE: usize = 80;
/// Refresh interval in milliseconds.
const REFRESH_MS: u32 = 2000;

// ─── Per-thread previous tick tracking for CPU% delta ────────────────────────

struct PrevTicks {
    entries: [(u32, u32); MAX_TASKS],     // (tid, cpu_ticks)
    net_entries: [(u32, u64); MAX_TASKS], // (tid, net_total_bytes)
    count: usize,
    prev_total: u32,
}

struct CpuPrev {
    prev_total: u32,
    prev_idle: u32,
}

// ─── Parsed thread entry ─────────────────────────────────────────────────────

struct TaskEntry {
    tid: u32,
    name: [u8; 24],
    name_len: usize,
    state: u8,
    priority: u8,
    uid: u16,
    user_pages: u32,
    cpu_pct_x10: u32, // CPU% * 10 (e.g. 123 = 12.3%)
    net_kbit: u32,    // Network rate in kbit/s (tx+rx)
}

// ─── Terminal size ───────────────────────────────────────────────────────────

/// Read LINES and COLUMNS from environment variables set by the terminal.
/// Falls back to 24 rows × 80 cols if the variables are absent or invalid.
fn get_terminal_size() -> (usize, usize) {
    let mut buf = [0u8; 8];
    let rows = {
        let n = anyos_std::env::get("LINES", &mut buf);
        if n != u32::MAX && n > 0 {
            parse_uint(&buf[..n as usize]).unwrap_or(24)
        } else {
            24
        }
    };
    let cols = {
        let n = anyos_std::env::get("COLUMNS", &mut buf);
        if n != u32::MAX && n > 0 {
            parse_uint(&buf[..n as usize]).unwrap_or(80)
        } else {
            80
        }
    };
    (rows.max(8), cols.max(40))
}

/// Parse an ASCII decimal string, stopping at the first non-digit byte.
fn parse_uint(bytes: &[u8]) -> Option<usize> {
    let mut val: usize = 0;
    let mut any = false;
    for &b in bytes {
        if b >= b'0' && b <= b'9' {
            val = val * 10 + (b - b'0') as usize;
            any = true;
        } else {
            break;
        }
    }
    if any {
        Some(val)
    } else {
        None
    }
}

// ─── Formatting helpers ──────────────────────────────────────────────────────

use anyos_std::fmt::{fmt_mem_pages as fmt_mem, fmt_pct, fmt_u32};

/// Format kbit/s as "X.X Mbit" string (right-aligned in 9 chars).
fn fmt_net_mbit<'a>(buf: &'a mut [u8; 16], kbit: u32) -> &'a str {
    if kbit == 0 {
        return "   0 Mbit";
    }
    let mbit_x10 = (kbit as u64 * 10 / 1000) as u32;
    let whole = mbit_x10 / 10;
    let frac = mbit_x10 % 10;
    let mut pos = 0usize;
    let mut tmp = [0u8; 10];
    let mut tpos = 10;
    if whole == 0 {
        tpos -= 1;
        tmp[tpos] = b'0';
    } else {
        let mut v = whole;
        while v > 0 {
            tpos -= 1;
            tmp[tpos] = b'0' + (v % 10) as u8;
            v /= 10;
        }
    }
    let int_len = 10 - tpos;
    buf[pos..pos + int_len].copy_from_slice(&tmp[tpos..10]);
    pos += int_len;
    buf[pos] = b'.';
    pos += 1;
    buf[pos] = b'0' + frac as u8;
    pos += 1;
    buf[pos..pos + 5].copy_from_slice(b" Mbit");
    pos += 5;
    core::str::from_utf8(&buf[..pos]).unwrap_or("?")
}

// ─── Data fetching ───────────────────────────────────────────────────────────

/// Fetch thread list and compute per-thread CPU% delta.
fn fetch_tasks(
    raw: &mut [u8; THREAD_ENTRY_SIZE * MAX_TASKS],
    prev: &mut PrevTicks,
    total_sched_ticks: u32,
    out: &mut [TaskEntry; MAX_TASKS],
) -> usize {
    let count = anyos_std::sys::sysinfo(1, raw);
    if count == u32::MAX || count == 0 {
        return 0;
    }
    let n = (count as usize).min(MAX_TASKS);
    let dt = total_sched_ticks.wrapping_sub(prev.prev_total);

    for i in 0..n {
        let off = i * THREAD_ENTRY_SIZE;
        let tid = u32::from_le_bytes([raw[off], raw[off + 1], raw[off + 2], raw[off + 3]]);
        let prio = raw[off + 4];
        let state = raw[off + 5];
        let mut name = [0u8; 24];
        name.copy_from_slice(&raw[off + 8..off + 32]);
        let name_len = name.iter().position(|&b| b == 0).unwrap_or(24);
        let user_pages =
            u32::from_le_bytes([raw[off + 32], raw[off + 33], raw[off + 34], raw[off + 35]]);
        let cpu_ticks =
            u32::from_le_bytes([raw[off + 36], raw[off + 37], raw[off + 38], raw[off + 39]]);
        let uid = u16::from_le_bytes([raw[off + 56], raw[off + 57]]);

        // Network bytes (tx at offset 64, rx at offset 72)
        let net_tx = u64::from_le_bytes([
            raw[off + 64],
            raw[off + 65],
            raw[off + 66],
            raw[off + 67],
            raw[off + 68],
            raw[off + 69],
            raw[off + 70],
            raw[off + 71],
        ]);
        let net_rx = u64::from_le_bytes([
            raw[off + 72],
            raw[off + 73],
            raw[off + 74],
            raw[off + 75],
            raw[off + 76],
            raw[off + 77],
            raw[off + 78],
            raw[off + 79],
        ]);
        let net_total = net_tx.wrapping_add(net_rx);

        let prev_ticks = prev.entries[..prev.count]
            .iter()
            .find(|e| e.0 == tid)
            .map(|e| e.1)
            .unwrap_or(cpu_ticks);

        let d_ticks = cpu_ticks.wrapping_sub(prev_ticks);
        let cpu_pct_x10 = if dt > 0 && d_ticks > 0 {
            (d_ticks as u64 * 1000 / dt as u64).min(1000) as u32
        } else {
            0
        };

        // Network rate: delta bytes over REFRESH_MS → kbit/s
        let prev_net = prev.net_entries[..prev.count]
            .iter()
            .find(|e| e.0 == tid)
            .map(|e| e.1)
            .unwrap_or(net_total);
        let d_net = net_total.wrapping_sub(prev_net);
        let net_kbit = if d_net > 0 {
            (d_net * 8 / REFRESH_MS as u64).min(u32::MAX as u64) as u32
        } else {
            0
        };

        out[i] = TaskEntry {
            tid,
            name,
            name_len,
            state,
            priority: prio,
            uid,
            user_pages,
            cpu_pct_x10,
            net_kbit,
        };
    }

    // Save current ticks for next delta
    prev.count = n;
    for i in 0..n {
        let off = i * THREAD_ENTRY_SIZE;
        let tid = u32::from_le_bytes([raw[off], raw[off + 1], raw[off + 2], raw[off + 3]]);
        let cpu_ticks =
            u32::from_le_bytes([raw[off + 36], raw[off + 37], raw[off + 38], raw[off + 39]]);
        let net_tx = u64::from_le_bytes([
            raw[off + 64],
            raw[off + 65],
            raw[off + 66],
            raw[off + 67],
            raw[off + 68],
            raw[off + 69],
            raw[off + 70],
            raw[off + 71],
        ]);
        let net_rx = u64::from_le_bytes([
            raw[off + 72],
            raw[off + 73],
            raw[off + 74],
            raw[off + 75],
            raw[off + 76],
            raw[off + 77],
            raw[off + 78],
            raw[off + 79],
        ]);
        prev.entries[i] = (tid, cpu_ticks);
        prev.net_entries[i] = (tid, net_tx.wrapping_add(net_rx));
    }
    prev.prev_total = total_sched_ticks;

    n
}

/// Fetch overall CPU load. Returns (overall_pct, total_sched_ticks).
fn fetch_cpu(cpu_prev: &mut CpuPrev) -> (u32, u32) {
    let mut buf = [0u8; 16 + 8 * 16];
    anyos_std::sys::sysinfo(3, &mut buf);

    let total = u32::from_le_bytes([buf[0], buf[1], buf[2], buf[3]]);
    let idle = u32::from_le_bytes([buf[4], buf[5], buf[6], buf[7]]);

    let dt = total.wrapping_sub(cpu_prev.prev_total);
    let di = idle.wrapping_sub(cpu_prev.prev_idle);
    let pct = if dt > 0 {
        100u32.saturating_sub(di.saturating_mul(100) / dt)
    } else {
        0
    };

    cpu_prev.prev_total = total;
    cpu_prev.prev_idle = idle;

    (pct, total)
}

/// Sort tasks by CPU% descending (simple insertion sort — max 64 entries).
fn sort_by_cpu_desc(tasks: &mut [TaskEntry], n: usize) {
    for i in 1..n {
        let mut j = i;
        while j > 0 && tasks[j].cpu_pct_x10 > tasks[j - 1].cpu_pct_x10 {
            tasks.swap(j, j - 1);
            j -= 1;
        }
    }
}

// ─── Main ────────────────────────────────────────────────────────────────────

fn main() {
    let mut args_buf = [0u8; anyos_std::process::ARGS_MAX];
    let raw = anyos_std::process::args(&mut args_buf);
    if raw.contains("--help") {
        anyos_std::println!("top - Display running processes\n\nUsage: top");
        return;
    }

    anyos_std::i18n::init();
    let tr = anyos_std::i18n::t;
    let mut raw_buf = [0u8; THREAD_ENTRY_SIZE * MAX_TASKS];
    let mut prev = PrevTicks {
        entries: [(0, 0); MAX_TASKS],
        net_entries: [(0, 0); MAX_TASKS],
        count: 0,
        prev_total: 0,
    };
    let mut cpu_prev = CpuPrev {
        prev_total: 0,
        prev_idle: 0,
    };

    // Default task entry for array init
    const EMPTY_TASK: TaskEntry = TaskEntry {
        tid: 0,
        name: [0; 24],
        name_len: 0,
        state: 0,
        priority: 0,
        uid: 0,
        user_pages: 0,
        cpu_pct_x10: 0,
        net_kbit: 0,
    };
    let mut tasks = [EMPTY_TASK; MAX_TASKS];

    // Pre-resolve uid→username cache (max 16 unique users)
    let mut uid_cache: [(u16, [u8; 16], u8); 16] = [(0, [0u8; 16], 0); 16];

    // Track how many lines we wrote last frame so we can clear leftover rows
    let mut prev_line_count: usize = 0;
    let mut first_frame = true;

    // Prime the CPU delta counters (first frame will show 0% CPU)
    fetch_cpu(&mut cpu_prev);

    loop {
        let (cpu_pct, total_sched_ticks) = fetch_cpu(&mut cpu_prev);
        let task_count = fetch_tasks(&mut raw_buf, &mut prev, total_sched_ticks, &mut tasks);
        sort_by_cpu_desc(&mut tasks, task_count);

        // Resolve usernames
        let mut uid_cache_len = 0usize;
        for i in 0..task_count {
            let uid = tasks[i].uid;
            let found = uid_cache[..uid_cache_len].iter().any(|e| e.0 == uid);
            if !found && uid_cache_len < 16 {
                let mut name_buf = [0u8; 16];
                let nlen = anyos_std::process::getusername(uid, &mut name_buf);
                let len = if nlen != u32::MAX && nlen > 0 {
                    (nlen as u8).min(15)
                } else {
                    0
                };
                uid_cache[uid_cache_len] = (uid, name_buf, len);
                uid_cache_len += 1;
            }
        }

        // Count states
        let mut running = 0u32;
        let mut blocked = 0u32;
        for i in 0..task_count {
            match tasks[i].state {
                1 => running += 1,
                2 => blocked += 1,
                _ => {}
            }
        }

        // Fetch memory info
        let mut mem_buf = [0u8; 16];
        anyos_std::sys::sysinfo(0, &mut mem_buf);
        let total_frames = u32::from_le_bytes([mem_buf[0], mem_buf[1], mem_buf[2], mem_buf[3]]);
        let free_frames = u32::from_le_bytes([mem_buf[4], mem_buf[5], mem_buf[6], mem_buf[7]]);
        let heap_used = u32::from_le_bytes([mem_buf[8], mem_buf[9], mem_buf[10], mem_buf[11]]);
        let heap_total = u32::from_le_bytes([mem_buf[12], mem_buf[13], mem_buf[14], mem_buf[15]]);
        let used_kb = total_frames.saturating_sub(free_frames) * 4;
        let total_kb = total_frames * 4;
        let mem_pct = if total_kb > 0 {
            used_kb as u64 * 100 / total_kb as u64
        } else {
            0
        };

        // Uptime
        let ticks = anyos_std::sys::uptime();
        let hz = anyos_std::sys::tick_hz();
        let total_secs = if hz > 0 { ticks / hz } else { 0 };
        let hours = total_secs / 3600;
        let mins = (total_secs % 3600) / 60;
        let secs = total_secs % 60;

        // ── Render ──
        // Flicker-free: on first frame clear screen, then only cursor-home +
        // overwrite each line with \x1B[K (erase to EOL) to avoid blanking.

        let (term_rows, term_cols) = get_terminal_size();

        if first_frame {
            anyos_std::print!("\x1B[2J");
            first_frame = false;
        }
        // Cursor home (top-left)
        anyos_std::print!("\x1B[H");

        let mut line_count: usize = 0;

        // Line 1: top header
        let mut t = [0u8; 12];
        anyos_std::print!("top - up ");
        if hours > 0 {
            anyos_std::print!("{}h ", fmt_u32(&mut t, hours as u32));
        }
        anyos_std::print!("{}m ", fmt_u32(&mut t, mins as u32));
        anyos_std::print!("{}s", fmt_u32(&mut t, secs as u32));
        anyos_std::print!("   Tasks: {}", fmt_u32(&mut t, task_count as u32));
        anyos_std::print!(", {} run", fmt_u32(&mut t, running));
        anyos_std::print!(", {} blk", fmt_u32(&mut t, blocked));
        anyos_std::println!("\x1B[K");
        line_count += 1;

        // Line 2: CPU + Memory
        anyos_std::print!("CPU: {}%", fmt_u32(&mut t, cpu_pct));
        anyos_std::print!("   Mem: {}", fmt_u32(&mut t, used_kb / 1024));
        anyos_std::print!("/{}M", fmt_u32(&mut t, total_kb / 1024));
        anyos_std::print!(" ({}%)", fmt_u32(&mut t, mem_pct as u32));
        anyos_std::print!("   Heap: {}", fmt_u32(&mut t, heap_used / 1024));
        anyos_std::print!("/{}K", fmt_u32(&mut t, heap_total / 1024));
        anyos_std::println!("\x1B[K");
        line_count += 1;

        // Blank line
        anyos_std::println!("\x1B[K");
        line_count += 1;

        // Table header
        // Fixed columns before NAME: "TID"(5) + " "(1) + "USER"(10) + " "(1) + "NET"(9) + " "(1) + "PRI"(3) + " "(1)
        //   + "STATE"(8) + " "(1) + "CPU%"(5) + " "(1) + "MEM"(6) + " "(1) = 53 chars
        let name_col_width = term_cols.saturating_sub(53).max(4);
        anyos_std::print!(
            "{:>5} {:<10} {:>9} {:>3} {:<8} {:>5} {:>6} {}",
            "TID",
            "USER",
            "NET",
            "PRI",
            "STATE",
            "CPU%",
            "MEM",
            "NAME"
        );
        anyos_std::println!("\x1B[K");
        line_count += 1;
        // Dynamic separator spanning the terminal width
        let sep_len = term_cols.min(256);
        for _ in 0..sep_len {
            anyos_std::print!("-");
        }
        anyos_std::println!("\x1B[K");
        line_count += 1;

        // Table rows — limit to remaining terminal rows (5 header lines above)
        let max_proc_rows = term_rows.saturating_sub(line_count);
        let visible_tasks = task_count.min(max_proc_rows);
        for i in 0..visible_tasks {
            let task = &tasks[i];
            let name_bytes = &task.name[..task.name_len];
            // Truncate name to available column width (safe: name is ASCII)
            let name_len = task.name_len.min(name_col_width);
            let name = core::str::from_utf8(&name_bytes[..name_len]).unwrap_or("???");

            let state_str = match task.state {
                0 => tr("Ready"),
                1 => tr("Running"),
                2 => tr("Blocked"),
                3 => tr("Dead"),
                _ => "?",
            };

            let username = uid_cache[..uid_cache_len]
                .iter()
                .find(|e| e.0 == task.uid)
                .and_then(|e| {
                    if e.2 > 0 {
                        core::str::from_utf8(&e.1[..e.2 as usize]).ok()
                    } else {
                        None
                    }
                })
                .unwrap_or("?");

            let mut cbuf = [0u8; 12];
            let cpu_str = if task.cpu_pct_x10 > 0 {
                fmt_pct(&mut cbuf, task.cpu_pct_x10)
            } else {
                "0.0%"
            };

            let mut mbuf = [0u8; 16];
            let mem_str = fmt_mem(&mut mbuf, task.user_pages);

            let mut nbuf = [0u8; 16];
            let net_str = fmt_net_mbit(&mut nbuf, task.net_kbit);

            anyos_std::print!(
                "{:>5} {:<10} {:>9} {:>3} {:<8} {:>5} {:>6} {}",
                task.tid,
                username,
                net_str,
                task.priority,
                state_str,
                cpu_str,
                mem_str,
                name
            );
            anyos_std::println!("\x1B[K");
            line_count += 1;
        }

        // Clear any leftover lines from previous frame (e.g. a process exited)
        while line_count < prev_line_count {
            anyos_std::println!("\x1B[K");
            line_count += 1;
        }
        prev_line_count = line_count;

        anyos_std::process::sleep(REFRESH_MS);
    }
}
