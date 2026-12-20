//! Host-only tests of the port history model and slow-scan delay parsing.
//! rustc --edition=2021 --test tests/anysonar_port_log.rs -o /tmp/anysonar-port-log && /tmp/anysonar-port-log
extern crate alloc;
#[path = "../apps/anysonar/src/port_log.rs"]
mod port_log;
use port_log::{Log, PortSet, State};

const A: [u8; 4] = [203, 0, 113, 7];
const B: [u8; 4] = [203, 0, 113, 8];

#[test]
fn briefly_open_port_is_never_forgotten() {
    let mut log = Log::new();
    assert!(log.record(A, 22, false, State::Open, "2026-12-20 10:00:00", "SSH", ""));
    // Later runs find it closed: still remembered, with both changes in the history.
    assert!(log.record(A, 22, false, State::Closed, "2026-12-20 11:00:00", "", ""));
    let p = log.host(A).unwrap().find(22, false).unwrap();
    assert_eq!(p.first_open, "2026-12-20 10:00:00");
    assert_eq!(p.last_open, "2026-12-20 10:00:00");
    assert_eq!(p.last_state, State::Closed);
    assert_eq!(p.events.len(), 2);
    assert_eq!(log.open_ever(), 1);
}

#[test]
fn repeated_open_counts_but_adds_no_event() {
    let mut log = Log::new();
    log.record(A, 80, false, State::Open, "t1", "HTTP", "");
    assert!(!log.record(A, 80, false, State::Open, "t2", "HTTP", "nginx"));
    let p = log.host(A).unwrap().find(80, false).unwrap();
    assert_eq!((p.open_count, p.events.len(), p.last_open.as_str(), p.banner.as_str()), (2, 1, "t2", "nginx"));
}

#[test]
fn closed_ports_only_become_ranges() {
    let mut log = Log::new();
    for p in 1..=1024u16 {
        assert!(!log.record(A, p, false, State::Closed, "t", "", ""));
    }
    let h = log.host(A).unwrap();
    assert!(h.ports.is_empty());
    assert_eq!(h.tcp_checked.to_text(), "1-1024");
    assert!(log.checked(A, 500, false));
    assert!(!log.checked(A, 1025, false));
    assert!(!log.checked(A, 500, true), "UDP is tracked separately");
}

#[test]
fn only_unchecked_ports_are_left_for_the_next_run() {
    let mut log = Log::new();
    log.record(A, 22, false, State::Closed, "t", "", "");
    log.record(A, 80, false, State::Filtered, "t", "", "");
    assert_eq!(log.unchecked(A, &[22, 80, 443], false), [443]);
    assert_eq!(log.unchecked(B, &[22], false), [22], "other host is untouched");
}

#[test]
fn port_set_merges_and_roundtrips() {
    let mut s = PortSet::new();
    for p in [5, 3, 4, 10, 8, 9, 65535, 1] { s.insert(p); }
    assert_eq!(s.to_text(), "1,3-5,8-10,65535");
    assert_eq!(PortSet::from_text(&s.to_text()), s);
    assert!(s.contains(9) && !s.contains(6) && s.contains(65535));
    assert_eq!(PortSet::from_text("junk,0,9-3,70000,22").to_text(), "22");
}

#[test]
fn event_list_is_bounded_and_keeps_first_observation() {
    let mut log = Log::new();
    for i in 0..100 {
        let st = if i % 2 == 0 { State::Open } else { State::Closed };
        log.record(A, 22, false, st, &format!("t{:03}", i), "", "");
    }
    let p = log.host(A).unwrap().find(22, false).unwrap();
    assert_eq!(p.events.len(), port_log::MAX_EVENTS);
    assert_eq!(p.events[0].at, "t000");
    assert_eq!(p.events.last().unwrap().at, "t099");
}

#[test]
fn hosts_with_findings_are_not_evicted() {
    let mut log = Log::new();
    for i in 0..port_log::MAX_HOSTS as u32 {
        let ip = (0x0A00_0000u32 + i).to_be_bytes();
        log.record(ip, 22, false, State::Open, "t", "", "");
    }
    // Full of findings: a new host is refused rather than dropping data.
    assert!(!log.record([9, 9, 9, 9], 22, false, State::Open, "t", "", ""));
    assert!(log.host([9, 9, 9, 9]).is_none());
}

#[test]
fn timestamp_format() {
    assert_eq!(port_log::stamp(&[0xEA, 0x07, 12, 5, 9, 3, 7, 0]), "2026-12-05 09:03:07");
}

#[test]
fn merge_keeps_every_finding_and_is_idempotent() {
    let mut mine = Log::new();
    mine.record(A, 22, false, State::Open, "2026-12-20 10:00:00", "SSH", "");
    mine.record(A, 22, false, State::Closed, "2026-12-20 11:00:00", "", "");
    let mut theirs = Log::new();
    theirs.record(A, 22, false, State::Open, "2026-12-18 09:00:00", "SSH", "OpenSSH 9");
    theirs.record(A, 80, false, State::Open, "2026-12-19 09:00:00", "HTTP", "");
    theirs.record(B, 443, false, State::Open, "2026-12-19 09:05:00", "HTTPS", "");
    for p in 1..=100u16 {
        theirs.record(A, p, false, State::Closed, "2026-12-19 09:00:00", "", "");
    }
    assert_eq!(mine.merge(&theirs), 0);
    assert_eq!(mine.open_ever(), 3);
    let p = mine.host(A).unwrap().find(22, false).unwrap();
    assert_eq!(p.first_open, "2026-12-18 09:00:00");
    assert_eq!(p.last_open, "2026-12-20 10:00:00");
    assert_eq!(p.last_state, State::Closed); // newest check wins
    assert_eq!(p.banner, "OpenSSH 9");
    assert_eq!(p.events.len(), 4);
    assert!(p.events.windows(2).all(|w| w[0].at <= w[1].at));
    assert!(mine.checked(A, 50, false));
    // Importing the same file again changes nothing.
    let before = (p.open_count, p.events.len(), mine.host(A).unwrap().scans);
    mine.merge(&theirs);
    let p = mine.host(A).unwrap().find(22, false).unwrap();
    assert_eq!(before, (p.open_count, p.events.len(), mine.host(A).unwrap().scans));
    assert_eq!(mine.open_ever(), 3);
}
