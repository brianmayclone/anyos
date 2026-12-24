//! Host-only tests of ping statistics and traceroute classification.
//! rustc --edition=2021 --test tests/anysonar_diag_stats.rs -o /tmp/anysonar-diag-stats && /tmp/anysonar-diag-stats
extern crate alloc;
#[macro_use]
#[path = "../apps/anysonar/src/tr.rs"]
mod tr;
#[path = "../apps/anysonar/src/diag_stats.rs"]
mod diag_stats;
use diag_stats::*;

fn s(at: u32, rtt: u32) -> Sample { Sample { at, rtt } }

#[test]
fn median_and_p95() {
    assert_eq!(median_sorted(&[]), LOST);
    assert_eq!(median_sorted(&[5]), 5);
    assert_eq!(median_sorted(&[1, 3]), 2);
    assert_eq!(median_sorted(&[1, 2, 9]), 2);
    let v: Vec<u32> = (1..=100).collect();
    assert_eq!(percentile_sorted(&v, 95), 95);
    assert_eq!(percentile_sorted(&v[..20], 95), 19);
    assert_eq!(percentile_sorted(&[7], 95), 7);
}

#[test]
fn stats_cover_the_window_only() {
    let samples = [s(0, 100_000), s(1000, 10_000), s(2000, LOST), s(3000, 20_000), s(4000, 30_000)];
    let st = window_stats(&samples, 4000, 3500); // from 500: drops the first sample
    assert_eq!((st.sent, st.recv), (4, 3));
    assert_eq!((st.min, st.max, st.avg, st.median), (10_000, 30_000, 20_000, 20_000));
    assert_eq!(st.p95, 30_000);
    assert_eq!(st.loss_x10, 250);
    assert_eq!(st.jitter, 10_000); // replies 10, 20, 30 ms: both steps are 10 ms
}

#[test]
fn stats_all_lost_and_empty() {
    assert_eq!(window_stats(&[], 10, 0), Stats::EMPTY);
    let st = window_stats(&[s(0, LOST), s(1, LOST)], 1, 0);
    assert_eq!((st.recv, st.loss_x10, st.avg, st.median, st.p95), (0, 1000, LOST, LOST, LOST));
}

#[test]
fn chart_buckets_are_time_aligned() {
    // 1 s interval, 60 s window, 100 columns: bucket is 1 s, one sample each.
    let samples: Vec<Sample> = (0..5).map(|i| s(i * 1000 + 10, if i == 2 { LOST } else { 10_000 * (i + 1) })).collect();
    let c = chart_series(&samples, 4500, 60_000, 100, 1000);
    assert_eq!(c, [10_000, 20_000, LOST, 40_000, 50_000]);
    // Two samples in one bucket: slowest wins; a lost one next to an answer is not a loss.
    let c = chart_series(&[s(0, 5), s(100, 9), s(200, LOST)], 300, 60_000, 100, 1000);
    assert_eq!(c, [9]);
    // Skipped bucket is a gap, not a loss.
    let c = chart_series(&[s(0, 5), s(2500, 6)], 2600, 60_000, 100, 1000);
    assert_eq!(c, [5, GAP, 6]);
}

#[test]
fn chart_keeps_only_the_newest_columns() {
    let samples: Vec<Sample> = (0..300).map(|i| s(i * 1000, i + 1)).collect();
    let c = chart_series(&samples, 299_000, 60_000, 50, 1000);
    assert_eq!(c.len(), 50);
    assert_eq!(*c.last().unwrap(), 300);
}

#[test]
fn hop_stats() {
    assert_eq!(hop_median(&[LOST, 4000, 2000]), 3000);
    assert_eq!(hop_median(&[LOST, LOST, LOST]), LOST);
    assert_eq!(hop_spread(&[LOST, 4000, 2500]), 1500);
    assert_eq!(hop_spread(&[LOST, 4000, LOST]), LOST);
}

#[test]
fn roles() {
    let gw = [192, 168, 1, 1];
    assert_eq!(classify(Some(gw), gw, false), Role::Gateway);
    assert_eq!(classify(Some([192, 168, 1, 7]), gw, false), Role::Local);
    assert_eq!(classify(Some([100, 64, 0, 1]), gw, false), Role::Provider);
    assert_eq!(classify(Some([100, 128, 0, 1]), gw, false), Role::Internet);
    assert_eq!(classify(Some([172, 31, 0, 1]), gw, false), Role::Local);
    assert_eq!(classify(Some([172, 32, 0, 1]), gw, false), Role::Internet);
    assert_eq!(classify(Some([9, 9, 9, 9]), gw, true), Role::Target);
    assert_eq!(classify(Some([62, 1, 2, 3]), gw, false), Role::Internet);
    assert_eq!(classify(None, gw, false), Role::Silent);
    // No known gateway must not turn 0.0.0.0 into the router.
    assert_eq!(classify(Some([0, 0, 0, 0]), [0; 4], false), Role::Internet);
}

#[test]
fn slow_hops_before_faster_ones() {
    // Hop 3 takes 90 ms but hop 4 answers in 20 ms: harmless.
    let h = [(1, 1_000), (2, 8_000), (3, 90_000), (4, 20_000), (5, 22_000)];
    assert_eq!(slow_but_harmless(&h), [3]);
    // A slow last hop is a real delay.
    let h = [(1, 1_000), (2, 8_000), (3, 90_000)];
    assert!(slow_but_harmless(&h).is_empty());
    // Small differences are noise.
    assert!(slow_but_harmless(&[(1, 5_000), (2, 2_000)]).is_empty());
    assert!(slow_but_harmless(&[(1, LOST), (2, 2_000)]).is_empty());
}
