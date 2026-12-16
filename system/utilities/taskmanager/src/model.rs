//! Decoding and display order are independent of widget row numbers.
use crate::types::*;
use alloc::vec::Vec;
use core::cmp::Reverse;

pub fn rate(now: u64, before: u64, ms: u32) -> u64 {
    if ms == 0 {
        return 0;
    }
    // Devices can disappear and reset their counters mid-session.
    ((now.saturating_sub(before) as u128 * 1000) / ms as u128).min(u64::MAX as u128) as u64
}

pub fn decode_tasks(
    records: &[u8],
    prev: &mut PrevTicks,
    dt: u32,
    ms: u32,
    tasks: &mut Vec<TaskEntry>,
) {
    tasks.clear();
    let mut next = PrevTicks::new();
    for row in records.chunks_exact(THREAD_ENTRY_SIZE) {
        let word = |i: usize| u32::from_le_bytes(row[i..i + 4].try_into().unwrap());
        let long = |i: usize| u64::from_le_bytes(row[i..i + 8].try_into().unwrap());
        let tid = word(0);
        let c = Counters {
            ticks: word(36),
            read: long(40),
            write: long(48),
            tx: long(64),
            rx: long(72),
        };
        let old = prev.get(&tid).copied().unwrap_or(c);
        let cpu = if dt == 0 {
            0
        } else {
            ((c.ticks.wrapping_sub(old.ticks) as u64 * 1000) / dt as u64).min(1000) as u32
        };
        let mut name: [u8; 24] = row[8..32].try_into().unwrap();
        // Keep task-provided names inside a single DataGrid cell.
        for b in &mut name {
            if *b == 0 {
                break;
            }
            if *b < 32 {
                *b = b' ';
            }
        }
        let task = TaskEntry {
            tid,
            name,
            priority: row[4],
            arch: row[6],
            uid: u16::from_le_bytes([row[56], row[57]]),
            parent_tid: word(60),
            is_child_thread: row[7] & 1 != 0,
            usage: Usage {
                state: row[5],
                cpu,
                pages: word(32),
                read: rate(c.read, old.read, ms),
                write: rate(c.write, old.write, ms),
                rx: rate(c.rx, old.rx, ms),
                tx: rate(c.tx, old.tx, ms),
            },
        };
        tasks.push(task);
        next.insert(tid, c);
    }
    *prev = next;
    tasks.sort_unstable_by_key(|t| t.tid);
}

impl Usage {
    pub fn io(self) -> u64 {
        self.read.saturating_add(self.write)
    }
    pub fn network(self) -> u64 {
        self.rx.saturating_add(self.tx)
    }
    fn include(&mut self, other: Usage) {
        self.cpu = (self.cpu + other.cpu).min(1000);
        self.read = self.read.saturating_add(other.read);
        self.write = self.write.saturating_add(other.write);
        self.rx = self.rx.saturating_add(other.rx);
        self.tx = self.tx.saturating_add(other.tx);
        self.pages = self.pages.saturating_add(other.pages);
        if other.state == 1 || (other.state == 0 && self.state != 1) {
            self.state = other.state;
        }
    }
}

#[derive(Default)]
pub struct Groups {
    pub rows: Vec<DisplayRow>,
    members: Vec<Vec<usize>>,
}

impl Groups {
    /// Input must be ordered by tid, as returned by decode_tasks.
    pub fn rebuild(&mut self, tasks: &[TaskEntry]) {
        let mut leaders: Vec<usize> = tasks
            .iter()
            .enumerate()
            .map(|(i, t)| {
                if !t.is_child_thread {
                    return i;
                }
                tasks
                    .binary_search_by_key(&t.parent_tid, |p| p.tid)
                    .unwrap_or(i)
            })
            .collect();
        // Path doubling also handles parents that are themselves threads.
        let mut depth = 1;
        while depth < tasks.len() {
            let mut changed = false;
            for i in 0..tasks.len() {
                let root = leaders[leaders[i]];
                if root != leaders[i] {
                    changed = true;
                    leaders[i] = root;
                }
            }
            if !changed {
                break;
            }
            depth *= 2;
        }
        self.rows.clear();
        self.members.resize_with(tasks.len(), Vec::new);
        for m in &mut self.members {
            m.clear();
        }
        for (i, &leader) in leaders.iter().enumerate() {
            self.members[leader].push(i);
        }
        for (i, m) in self.members.iter().enumerate() {
            if m.is_empty() {
                continue;
            }
            let mut usage = tasks[m[0]].usage;
            for &j in &m[1..] {
                usage.include(tasks[j].usage);
            }
            self.rows.push(DisplayRow {
                task_idx: i,
                count: m.len(),
                usage,
                child: false,
            });
        }
        self.rows.sort_unstable_by_key(|r| {
            (
                Reverse(r.usage.cpu),
                Reverse(r.usage.io()),
                Reverse(r.usage.pages),
                r.task_idx,
            )
        });
    }

    /// Keep a matching child visible under its leader even when the group
    /// was collapsed before the search. Clearing the search restores it.
    pub fn visible(
        &self,
        tasks: &[TaskEntry],
        expanded: &[u32],
        query: &str,
        rows: &mut Vec<DisplayRow>,
    ) {
        rows.clear();
        let needle = query.trim().as_bytes();
        let numeric = query.trim().parse::<u32>().ok();
        let matches = |i: usize| {
            let task = &tasks[i];
            needle.is_empty()
                || numeric == Some(task.tid)
                || task
                    .name()
                    .as_bytes()
                    .windows(needle.len())
                    .any(|s| s.eq_ignore_ascii_case(needle))
        };
        for group in &self.rows {
            let i = group.task_idx;
            let members = &self.members[i];
            let hit = matches(i);
            if !hit && !members.iter().copied().any(matches) {
                continue;
            }
            rows.push(*group);
            if group.count > 1 && (!hit || expanded.contains(&tasks[i].tid)) {
                for &j in members {
                    if hit || matches(j) {
                        rows.push(DisplayRow {
                            task_idx: j,
                            count: 1,
                            child: true,
                            usage: tasks[j].usage,
                        });
                    }
                }
            }
        }
    }
}
