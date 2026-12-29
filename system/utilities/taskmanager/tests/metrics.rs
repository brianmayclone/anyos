//! Run with rustc --edition 2021 --test tests/metrics.rs -o /tmp/taskmanager-tests
#![allow(dead_code)]

extern crate alloc;
extern crate self as anyos_std;

pub mod sys {
    pub const MAX_CPU_FREQ_CORES: usize = 64;
}
#[path = "../../../../libs/stdlib/src/quantity.rs"]
mod quantity;
pub mod i18n {
    /// English keys are the English texts.
    pub fn t(key: &str) -> &str {
        key
    }
    pub fn decimal(tenths: u64) -> String {
        super::quantity::decimal(tenths, "en")
    }
}
#[path = "../src/format.rs"]
mod format;
#[path = "../src/model.rs"]
mod model;
#[path = "../src/types.rs"]
mod types;
use model::*;
use types::*;

fn record(tid: u32, name: &str, parent: Option<u32>) -> [u8; THREAD_ENTRY_SIZE] {
    let mut row = [0; THREAD_ENTRY_SIZE];
    row[..4].copy_from_slice(&tid.to_le_bytes());
    row[8..8 + name.len()].copy_from_slice(name.as_bytes());
    row[7] = parent.is_some() as u8;
    row[60..64].copy_from_slice(&parent.unwrap_or(0).to_le_bytes());
    row
}

// A single large program can have hundreds of threads.
const MAX_TASKS: usize = 1000;

#[test]
fn iec_units_and_memory_above_4gib() {
    assert_eq!(format::bytes(0), "0 B");
    assert_eq!(format::bytes(1536), "1.5 KiB");
    assert_eq!(format::speed(1024 * 1024), "1.0 MiB/s");
    assert_eq!(format::pages(1 << 28), "1.0 TiB");
    assert_eq!(format::bytes(u64::MAX), "15.9 EiB");
    assert_eq!(format::percent(1, 0), 0);
    assert_eq!(format::percent(100, 50), 100);
}

#[test]
fn missed_samples_and_reset_do_not_create_spikes() {
    assert_eq!(rate(500, 100, 2000), 200);
    assert_eq!(rate(500, 100, 500), 800);
    assert_eq!(rate(500, 100, 0), 0);
    assert_eq!(rate(1, 100, 1000), 0);
    assert_eq!(rate(u64::MAX, 0, 1), u64::MAX);
}

#[test]
fn decode_ticks_wrap_and_split_directions() {
    let mut row = record(42, "task\x1e\x1f", None);
    row[4..7].copy_from_slice(&[80, 1, 1]);
    row[32..36].copy_from_slice(&400u32.to_le_bytes());
    row[36..40].copy_from_slice(&(u32::MAX - 19).to_le_bytes());
    row[40..48].copy_from_slice(&100u64.to_le_bytes());
    row[56..58].copy_from_slice(&270u16.to_le_bytes());
    let mut prev = PrevTicks::new();
    let mut tasks = Vec::new();
    decode_tasks(&row, &mut prev, 50, 1000, &mut tasks);
    assert_eq!(tasks[0].usage.read, 0);
    row[36..40].copy_from_slice(&5u32.to_le_bytes());
    row[40..48].copy_from_slice(&120u64.to_le_bytes());
    row[48..56].copy_from_slice(&140u64.to_le_bytes());
    row[64..72].copy_from_slice(&60u64.to_le_bytes());
    row[72..80].copy_from_slice(&400u64.to_le_bytes());
    decode_tasks(&row, &mut prev, 100, 2000, &mut tasks);
    let t = &tasks[0];
    assert_eq!(
        (t.priority, t.arch, t.uid, t.name()),
        (80, 1, 270, "task  ")
    );
    assert_eq!((t.usage.pages, t.usage.cpu, t.usage.state), (400, 250, 1));
    assert_eq!(
        (t.usage.read, t.usage.write, t.usage.rx, t.usage.tx),
        (10, 70, 200, 30)
    );
    decode_tasks(&[], &mut prev, 100, 2000, &mut tasks);
    assert!(tasks.is_empty() && prev.is_empty());
}

#[test]
fn full_snapshot_and_partial_record() {
    let mut bytes = Vec::new();
    for tid in (1..=MAX_TASKS as u32).rev() {
        bytes.extend(record(tid, "worker", Some(tid + 1)));
    }
    bytes.extend([0; THREAD_ENTRY_SIZE - 1]);
    let mut tasks = Vec::new();
    decode_tasks(&bytes, &mut PrevTicks::new(), 0, 0, &mut tasks);
    assert_eq!(tasks.len(), MAX_TASKS);
    assert_eq!(tasks[0].tid, 1);
    let mut groups = Groups::default();
    groups.rebuild(&tasks);
    assert_eq!(groups.rows.len(), 1);
    assert_eq!(groups.rows[0].count, MAX_TASKS);
    assert_eq!(tasks[groups.rows[0].task_idx].tid, MAX_TASKS as u32);
}

#[test]
fn grouping_search_and_collapsing() {
    let bytes = [
        record(43, "worker", Some(42)),
        record(42, "thread", Some(41)),
        record(41, "main", None),
        record(45, "other", None),
    ]
    .concat();
    let mut tasks = Vec::new();
    decode_tasks(&bytes, &mut PrevTicks::new(), 0, 0, &mut tasks);
    tasks[0].usage.pages = 256;
    tasks[1].usage.rx = 56;
    tasks[2].usage = Usage {
        cpu: 305,
        read: 34,
        rx: 4,
        state: 1,
        ..Usage::default()
    };
    tasks[3].usage.pages = 4096;
    let mut groups = Groups::default();
    groups.rebuild(&tasks);
    assert_eq!(groups.rows.len(), 2);
    let top = groups.rows[0];
    assert_eq!(
        (
            top.task_idx,
            top.count,
            top.usage.cpu,
            top.usage.network(),
            top.usage.pages,
            top.usage.state
        ),
        (0, 3, 305, 60, 256, 1)
    );
    let mut visible = Vec::new();
    groups.visible(&tasks, &[], "", &mut visible);
    assert_eq!(visible.len(), 2);
    groups.visible(&tasks, &[41], "", &mut visible);
    assert_eq!(visible.len(), 5);
    for query in ["  WORk  ", "43"] {
        groups.visible(&tasks, &[], query, &mut visible);
        assert_eq!(visible.len(), 2);
        assert!(visible[1].child);
        assert_eq!(tasks[visible[1].task_idx].tid, 43);
    }
    groups.visible(&tasks, &[], "missing", &mut visible);
    assert!(visible.is_empty());
}

#[test]
fn ring_history_preserves_samples_and_expires_peak() {
    let mut h = MetricHistory::new();
    h.push(1 << 42);
    for _ in 1..GRAPH_SAMPLES {
        h.push(1);
    }
    assert_eq!(h.get(0), 1);
    assert_eq!(h.max(), 1 << 42);
    h.push(0);
    assert_eq!(h.count, GRAPH_SAMPLES);
    assert_eq!(h.max(), 1);
    assert_eq!(h.get(0), 0);
    assert_eq!(h.get(GRAPH_SAMPLES - 1), 1);
}

#[test]
fn left_out_rows_are_counted() {
    for (rows, lines, expected) in
        [(0, 7, (0, 0)), (3, 3, (3, 0)), (4, 3, (2, 2)), (2, 1, (0, 2)), (2, -1, (0, 2))]
    {
        assert_eq!(format::fit(rows, lines), expected);
    }
}
