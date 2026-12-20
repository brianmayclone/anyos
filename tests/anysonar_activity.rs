//! Host-only tests of the per-function history model.
//! rustc --edition=2021 --test tests/anysonar_activity.rs -o /tmp/anysonar-activity && /tmp/anysonar-activity
extern crate alloc;
#[path = "../apps/anysonar/src/activity.rs"]
mod activity;
use activity::*;

fn e(kind: &str, at: &str, summary: &str) -> Entry {
    make(kind, at, "1.1.1.1", summary, "detail").unwrap()
}

#[test]
fn rejects_unknown_kind_and_empty_summary() {
    assert!(make("bogus", "2026-12-20 10:00", "x", "s", "").is_none());
    assert!(make("ping", "2026-12-20 10:00", "x", "  ", "").is_none());
    assert!(make("ping", "2026-12-20 10:00", "x", "ok", "").is_some());
}

#[test]
fn fields_are_clamped_on_char_boundaries() {
    let long = "ä".repeat(5000);
    let x = make("dns", "2026-12-20 10:00", &long, &long, &long).unwrap();
    assert!(x.target.len() <= MAX_FIELD && x.summary.len() <= MAX_FIELD && x.detail.len() <= MAX_DETAIL);
    assert!(x.detail.chars().all(|c| c == 'ä'));
}

#[test]
fn oldest_of_a_kind_fall_out_but_other_kinds_stay() {
    let mut l = Vec::new();
    push(&mut l, e("dns", "2026-01-01 00:00", "keep"));
    for i in 0..(MAX_PER_KIND + 5) {
        push(&mut l, e("ping", &format!("2026-02-01 00:{:02}", i % 60), &format!("run {}", i)));
    }
    assert_eq!(l.iter().filter(|x| x.kind == "ping").count(), MAX_PER_KIND);
    assert_eq!(l.iter().filter(|x| x.kind == "dns").count(), 1);
    assert!(!l.iter().any(|x| x.summary == "run 0"));
    assert!(l.iter().any(|x| x.summary == format!("run {}", MAX_PER_KIND + 4)));
}

#[test]
fn newest_first_per_kind_and_clear() {
    let mut l = Vec::new();
    push(&mut l, e("trace", "2026-12-20 09:00", "a"));
    push(&mut l, e("ping", "2026-12-20 09:30", "p"));
    push(&mut l, e("trace", "2026-12-20 10:00", "b"));
    let t = of_kind(&l, "trace");
    assert_eq!(t.iter().map(|x| x.summary.as_str()).collect::<Vec<_>>(), ["b", "a"]);
    clear_kind(&mut l, "trace");
    assert_eq!(l.len(), 1);
    assert_eq!(l[0].kind, "ping");
}

#[test]
fn merge_is_idempotent_and_sorted() {
    let mut mine = vec![e("scan", "2026-12-20 10:00", "5 Geräte")];
    let theirs = vec![e("scan", "2026-12-19 08:00", "4 Geräte"), e("scan", "2026-12-20 10:00", "5 Geräte")];
    assert_eq!(merge(&mut mine, &theirs), 1);
    assert_eq!(mine.len(), 2);
    assert_eq!(mine[0].at, "2026-12-19 08:00");
    assert_eq!(merge(&mut mine, &theirs), 0);
    assert_eq!(mine.len(), 2);
}

#[test]
fn merge_respects_the_limit() {
    let mut mine = Vec::new();
    let theirs: Vec<Entry> = (0..(MAX_PER_KIND + 10)).map(|i| e("dns", &format!("2026-03-01 {:02}:{:02}", i / 60, i % 60), &format!("q{}", i))).collect();
    merge(&mut mine, &theirs);
    assert_eq!(mine.len(), MAX_PER_KIND);
    assert_eq!(mine.last().unwrap().summary, format!("q{}", MAX_PER_KIND + 9));
}

#[test]fn same_run_on_distinct_networks_remains_distinct(){let mut a=e("scan","2026-12-20 10:00","scan");a.network="network-a".into();let mut b=a.clone();b.network="network-b".into();let mut list=vec![a];assert_eq!(merge(&mut list,&[b]),1);assert_eq!(list.len(),2);}
