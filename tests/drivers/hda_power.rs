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

#[derive(Default)]
struct Link {
    pending: std::collections::VecDeque<(u32, u32)>,
    sends: usize,
    reads: usize,
}

fn request(
    replies: &mut hda_rings::Replies,
    link: &mut Link,
    codec: u8,
    answer: Option<u32>,
) -> Option<u32> {
    replies.exchange(
        link,
        codec,
        |link| {
            link.sends += 1;
            if let Some(value) = answer {
                link.pending.push_back((value, u32::from(codec)));
            }
            true
        },
        |link| {
            link.reads += 1;
            link.pending.pop_front()
        },
    )
}

#[test]
fn late_unplug_does_not_replace_the_next_plug_reading() {
    let mut replies = hda_rings::Replies::default();
    let mut link = Link::default();
    assert_eq!(request(&mut replies, &mut link, 2, None), None);
    assert_eq!(link.reads, 100_000);
    // Neither an unsolicited event nor another codec resolves the timeout.
    link.pending.extend([(123, 0x12), (456, 1)]);
    for i in 1..=4 {
        assert_eq!(request(&mut replies, &mut link, 2, Some(99)), None);
        assert_eq!((link.sends, link.reads), (1, 100_000 + i));
    }
    link.pending.push_back((0, 2));
    assert_eq!(request(&mut replies, &mut link, 2, Some(1 << 31)), Some(1 << 31));
    assert_eq!(link.sends, 2);
    assert!(link.pending.is_empty());
}

#[test]
fn late_pin_write_is_consumed_while_querying_another_codec() {
    let mut replies = hda_rings::Replies::default();
    let mut link = Link::default();
    assert_eq!(request(&mut replies, &mut link, 0, None), None);
    link.pending.extend([(42, 0x11), (0, 0)]);
    assert_eq!(request(&mut replies, &mut link, 1, Some(77)), Some(77));
    assert_eq!(request(&mut replies, &mut link, 0, Some(0x40)), Some(0x40));
    assert_eq!((link.sends, link.pending.len()), (3, 0));
}

#[test]
fn independent_timeouts_survive_until_reply_or_link_reset() {
    let mut replies = hda_rings::Replies::default();
    let mut link = Link::default();
    for codec in [0, 14] {
        assert_eq!(request(&mut replies, &mut link, codec, None), None);
    }
    link.pending.push_back((0, 14));
    assert_eq!(request(&mut replies, &mut link, 0, Some(88)), None);
    assert_eq!(request(&mut replies, &mut link, 14, Some(12)), Some(12));
    assert_eq!(request(&mut replies, &mut link, 0, Some(88)), None);
    assert_eq!(link.sends, 3);
    replies = hda_rings::Replies::default();
    assert_eq!(request(&mut replies, &mut link, 0, Some(88)), Some(88));
}

#[test]
fn retire_before_sending_and_allow_the_last_poll() {
    let mut replies = hda_rings::Replies::default();
    let mut link = Link::default();
    assert_eq!(request(&mut replies, &mut link, 3, None), None);
    link.pending.push_back((0, 3));
    let refused = replies.exchange(
        &mut link,
        3,
        |link| {
            assert!(link.pending.is_empty(), "old reply must precede submission");
            false
        },
        |link| link.pending.pop_front(),
    );
    assert_eq!(refused, None);
    let mut polls = 0;
    let last = replies.exchange(
        &mut polls,
        3,
        |polls| {
            assert_eq!(*polls, 0, "a refused command has no reply to drain");
            true
        },
        |polls| {
            *polls += 1;
            (*polls == 100_000).then_some((0x40, 3))
        },
    );
    assert_eq!(last, Some(0x40));
}
