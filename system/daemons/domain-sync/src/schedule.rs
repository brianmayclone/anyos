// SPDX-License-Identifier: MIT
pub fn delay(failures: &mut u32, failed: bool, current: bool, random: u16) -> u32 {
    if failed {
        *failures = failures.saturating_add(1).min(5);
        return (60 << (*failures - 1)).min(900);
    }
    *failures = 0;
    if current {
        90 * 60 + u32::from(random) % 1801
    } else {
        60
    }
}

#[test]
fn retry_is_bounded_and_resets_after_success() {
    let mut failures = 0;
    for expected in [60, 120, 240, 480, 900, 900] {
        assert_eq!(delay(&mut failures, true, false, 0), expected);
    }
    assert_eq!(delay(&mut failures, false, true, 0), 5400);
    assert_eq!(delay(&mut failures, false, true, 1800), 7200);
    assert_eq!(delay(&mut failures, true, false, 0), 60);
    assert_eq!(delay(&mut failures, false, false, 0), 60);
    assert_eq!(failures, 0);
}
