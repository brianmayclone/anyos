// SPDX-License-Identifier: MIT
//! HDA function group power capability and ring shutdown checks.
#[path = "../../drivers/audio/hda_rings.rs"]
mod hda_rings;
#[allow(dead_code)]
#[path = "../../drivers/audio/hda_route.rs"]
mod hda_route;
#[allow(dead_code)]
#[path = "../../drivers/audio/intel_cavs.rs"]
mod intel_cavs;

struct Fake {
    answer: Option<u32>,
    request: Option<(u16, u32)>,
}

impl hda_route::Codec for Fake {
    fn command(&mut self, group: u16, verb: u32) -> Option<u32> {
        assert!(self.request.replace((group, verb)).is_none(), "second codec command");
        self.answer
    }

    fn wait(&mut self, _: u64) {
        panic!("unexpected wait during capability query");
    }
}

fn query(group: u16, answer: Option<u32>) -> Result<Option<(u32, bool)>, ()> {
    let mut codec = Fake { answer, request: None };
    let result = hda_route::idle_support(&mut codec, group);
    assert_eq!(codec.request, (1..=127).contains(&group).then_some((group, 0xf000f)));
    result
}

#[test]
fn invalid_group_never_reaches_codec() {
    for group in [0, 128, 129, 256, u16::MAX] {
        assert_eq!(query(group, Some(9)), Ok(None));
    }
}

#[test]
fn no_response_is_distinct_from_no_supported_states() {
    assert_eq!(query(1, None), Err(()));
    assert_eq!(query(1, Some(0)), Ok(Some((0, false))));
}

#[test]
fn every_reserved_bit_invalidates_the_response() {
    for bit in 5..=28 {
        assert_eq!(query(42, Some(0xe000_001f | (1 << bit))), Ok(None), "bit {bit}");
    }
    assert_eq!(query(42, Some(u32::MAX)), Ok(None));
}

#[test]
fn preserves_valid_flags_and_requires_both_d0_and_d3() {
    for flags in 0..8u32 {
        for states in 0..32u32 {
            let raw = (flags << 29) | states;
            let both = states & 1 != 0 && states & 8 != 0;
            assert_eq!(query(127, Some(raw)), Ok(Some((raw, both))), "raw {raw:#x}");
        }
    }
}

/// Record each access in order. A read has no write payload.
fn check_shutdown(rounds: usize, success: bool, status: impl Fn(usize) -> [u8; 2]) {
    let trace = std::cell::RefCell::new(Vec::new());
    let mut reads = 0;
    let stopped = hda_rings::stop_and_ack(
        |at| {
            assert!(reads < 2000, "exceeded the 1000-round shutdown bound");
            trace.borrow_mut().push((at, None));
            let value = status(reads / 2)[reads % 2];
            reads += 1;
            value
        },
        |at, value| trace.borrow_mut().push((at, Some(value))),
    );
    assert_eq!(stopped, success);
    let mut accesses = trace.into_inner().into_iter();
    assert_eq!(accesses.next(), Some((0x4c, Some(0))));
    assert_eq!(accesses.next(), Some((0x5c, Some(0))));
    for round in 1..=rounds {
        assert_eq!(accesses.next(), Some((0x4c, None)), "CORB round {round}");
        assert_eq!(accesses.next(), Some((0x5c, None)), "RIRB round {round}");
    }
    if success {
        assert_eq!(accesses.next(), Some((0x5d, Some(5))));
    }
    assert_eq!(accesses.next(), None);
}

#[test]
fn acknowledge_only_after_both_run_bits_clear() {
    check_shutdown(1, true, |_| [0, 0]);
    check_shutdown(3, true, |i| [[2, 3], [0, 3], [1, 5]][i]);
}

#[test]
fn either_stuck_ring_or_unreadable_register_prevents_ack() {
    for pair in [[2, 0], [0, 2], [2, 2], [0xff, 0], [0, 0xff], [0xff, 0xff]] {
        check_shutdown(1000, false, |_| pair);
    }
}

#[test]
fn alternating_stops_never_count_as_a_joint_stop() {
    check_shutdown(1000, false, |i| if i % 2 == 0 { [0, 2] } else { [2, 0] });
}

#[test]
fn last_allowed_round_can_ack_but_no_extra_round_is_allowed() {
    check_shutdown(1000, true, |i| if i < 999 { [2, 2] } else { [0, 0] });
    check_shutdown(1000, false, |i| if i < 1000 { [2, 2] } else { [0, 0] });
}
