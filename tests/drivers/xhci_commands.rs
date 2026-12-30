// SPDX-License-Identifier: MIT
//! rustc --edition 2021 --test tests/drivers/xhci_commands.rs
#[path = "../../drivers/usb/xhci/commands.rs"]
mod commands;
use commands::*;

const SUCCESS: u8 = 1;
const RING: u64 = 0x1_2345_6000;
const LAST: u64 = RING + 254 * 16;

fn after(entry: u64) -> u64 {
    if entry + 16 == RING + 255 * 16 { RING } else { entry + 16 }
}

/// A controller that carries out one command after the other. It stands still
/// at `stuck` until that is taken back.
struct Controller {
    next: u64,
    end: u64,
    stuck: Option<u64>,
    /// Does not tell where it stands
    quiet: bool,
}

impl Controller {
    fn new() -> Self {
        Self { next: RING, end: RING, stuck: None, quiet: false }
    }

    fn command(&mut self, table: &mut Commands) -> Ticket {
        let ticket = table.expect(self.end, 0).expect("no room");
        self.end = after(self.end);
        ticket
    }

    fn doorbell(&mut self, table: &mut Commands) {
        while self.next != self.end && self.stuck != Some(self.next) {
            table.complete(self.next, SUCCESS, (self.next >> 4) as u8);
            self.next = after(self.next);
        }
    }

    /// 4.6.1.2: first the aborted command, then the ring at the next one
    fn abort(&mut self, table: &mut Commands) -> bool {
        let victim = table.running().unwrap();
        table.stopping();
        let value = abort_request(victim.entry);
        assert_eq!((value & 63, value >> 12), (4, RING >> 12));
        if self.stuck.take().is_some() {
            table.complete(self.next, ABORTED, 0);
            self.next = after(self.next);
        }
        if !self.quiet {
            table.complete(self.next, 24, 0);
        }
        table.stopped(victim, self.end)
    }
}

const TAKEN_BACK: Option<Answer> = Some(Answer { code: ABORTED, slot: 0 });

#[test]
fn a_command_that_hangs_costs_only_itself() {
    for quiet in [false, true] {
        // Also with the hanging one in the last entry before the ring starts over
        for before in [0, 254] {
            let mut table = Commands::default();
            let mut xhc = Controller { quiet, ..Controller::new() };
            for _ in 0..before {
                let ticket = xhc.command(&mut table);
                xhc.doorbell(&mut table);
                assert_eq!(table.finish(ticket).unwrap().code, SUCCESS);
            }
            xhc.stuck = Some(xhc.end);
            assert_eq!(xhc.end == LAST, before == 254);
            let hangs = xhc.command(&mut table);
            let neighbours = [xhc.command(&mut table), xhc.command(&mut table)];
            xhc.doorbell(&mut table);
            assert_eq!(table.running(), Some(hangs));
            assert!(xhc.abort(&mut table));
            assert_eq!(table.finish(hangs), TAKEN_BACK);
            assert!(table.waiting() && neighbours.iter().all(|t| !table.answered(*t)));
            xhc.doorbell(&mut table);
            for ticket in neighbours {
                assert_eq!(table.finish(ticket).unwrap().code, SUCCESS);
            }
            assert!(!table.waiting());
        }
    }
}

#[test]
fn an_answer_in_the_last_moment_counts() {
    let mut table = Commands::default();
    let mut xhc = Controller::new();
    let ticket = xhc.command(&mut table);
    let victim = table.running().unwrap();
    table.stopping();
    xhc.doorbell(&mut table);
    table.complete(xhc.next, 24, 0);
    assert!(table.stopped(victim, xhc.end));
    assert_eq!(table.finish(ticket).unwrap().code, SUCCESS);
}

#[test]
fn the_abort_can_hit_the_next_one() {
    let mut table = Commands::default();
    let mut xhc = Controller::new();
    let tickets = [xhc.command(&mut table), xhc.command(&mut table), xhc.command(&mut table)];
    let victim = table.running().unwrap();
    table.stopping();
    table.complete(tickets[0].entry, SUCCESS, 1);
    table.complete(tickets[1].entry, ABORTED, 0);
    table.complete(tickets[2].entry, 24, 0);
    assert!(table.stopped(victim, xhc.end));
    assert_eq!(table.finish(tickets[0]).unwrap().code, SUCCESS);
    assert_eq!(table.finish(tickets[1]), TAKEN_BACK);
    assert_eq!(table.running(), Some(tickets[2]));
}

#[test]
fn an_entry_is_not_used_again_before_its_answer() {
    let mut table = Commands::default();
    let old = table.expect(RING, 0).unwrap();
    assert_eq!(table.finish(old), None);
    assert_eq!(table.expect(RING, 0), None);
    table.complete(RING, SUCCESS, 3);
    // The late answer is gone, and the old ticket is worth nothing.
    let new = table.expect(RING, 0).unwrap();
    assert_ne!(old, new);
    assert!(!table.answered(new) && !table.answered(old));
    table.complete(RING, SUCCESS, 4);
    assert_eq!(table.finish(old), None);
    assert_eq!(table.finish(new).unwrap().slot, 4);
}

#[test]
fn the_oldest_command_is_the_one_that_runs() {
    let mut table = Commands::default();
    let mut xhc = Controller::new();
    let first = xhc.command(&mut table);
    let second = xhc.command(&mut table);
    table.complete(first.entry, SUCCESS, 1);
    table.finish(first);
    // It takes the free place in front of the second one.
    xhc.command(&mut table);
    assert_eq!(table.running(), Some(second));
}

#[test]
fn without_any_word_about_the_command_the_controller_counts_as_lost() {
    let mut table = Commands::default();
    let ticket = table.expect(RING, 0).unwrap();
    table.stopping();
    assert!(!table.stopped(ticket, after(RING)));
    // The place where it stands says nothing about how the command ended.
    table.complete(after(RING), 24, 0);
    assert!(!table.stopped(ticket, after(RING)));
    assert!(!table.answered(ticket));
}

#[test]
fn a_ring_that_stands_elsewhere_is_noticed() {
    let mut table = Commands::default();
    let ticket = table.expect(RING, 0).unwrap();
    table.stopping();
    table.complete(RING, ABORTED, 0);
    table.complete(RING + 64, 24, 0);
    assert!(!table.stopped(ticket, after(RING)));
}

#[test]
fn room_ends_and_comes_back() {
    let mut table = Commands::default();
    let tickets: Vec<_> = (0..8).map(|i| table.expect(RING + i * 16, 0).unwrap()).collect();
    assert_eq!(table.expect(RING + 128, 0), None);
    table.complete(RING + 32, SUCCESS, 1);
    table.finish(tickets[2]);
    assert!(table.expect(RING + 128, 0).is_some());
}

#[test]
fn ended_waiters_release_only_their_own_completed_commands() {
    let mut table = Commands::default();
    let mut ctrl = Controller::new();
    for round in 0..40 {
        let mut tickets = Vec::new();
        for owner in 1..=8 {
            tickets.push(table.expect(ctrl.end, owner).unwrap());
            ctrl.end = after(ctrl.end);
        }
        let snapshot = table.waiters();
        assert_eq!(snapshot.iter().flatten().count(), 8);
        if round % 2 == 0 {
            ctrl.doorbell(&mut table);
        }
        for (ticket, owner) in snapshot.into_iter().flatten() {
            assert_eq!(ticket, tickets[owner as usize - 1]);
            if owner != 8 {
                assert_eq!(table.finish(ticket).is_some(), round % 2 == 0);
            }
        }
        assert_eq!(table.waiters().into_iter().flatten().collect::<Vec<_>>(), [(tickets[7], 8)]);
        if round % 2 != 0 {
            assert!(table.expect(ctrl.end, 9).is_none());
            ctrl.doorbell(&mut table);
        }
        assert_eq!(table.finish(tickets[7]).unwrap().code, SUCCESS);
    }
}

#[test]
fn stale_waiter_snapshot_cannot_finish_a_reused_entry() {
    let mut table = Commands::default();
    let old = table.expect(RING, 12).unwrap();
    let snapshot = table.waiters();
    table.complete(RING, SUCCESS, 3);
    table.finish(old).unwrap();
    let new = table.expect(RING, 12).unwrap();
    assert_eq!(table.finish(snapshot[0].unwrap().0), None);
    table.complete(RING, SUCCESS, 4);
    assert_eq!(table.finish(new).unwrap().slot, 4);
    table.expect(RING, 0).unwrap();
    assert!(table.waiters().iter().all(Option::is_none));
}

#[test]
fn a_full_table_without_waiters_can_still_abort_the_stuck_head() {
    let mut table = Commands::default();
    let mut ctrl = Controller::new();
    ctrl.stuck = Some(RING);
    for owner in 1..=8 {
        let ticket = table.expect(ctrl.end, owner).unwrap();
        ctrl.end = after(ctrl.end);
        assert!(table.finish(ticket).is_none());
    }
    assert!(table.expect(ctrl.end, 9).is_none());
    assert!(!table.abandoned_timeout(|| 5, 5000));
    assert!(!table.abandoned_timeout(|| 5004, 5000));
    assert!(table.abandoned_timeout(|| 5005, 5000));
    assert!(ctrl.abort(&mut table));
    ctrl.doorbell(&mut table);
    assert!(!table.abandoned_timeout(|| 90000, 5000));
    assert!(table.expect(ctrl.end, 9).is_some());
}

#[test]
fn an_abandoned_deadline_never_applies_to_the_next_command() {
    let mut table = Commands::default();
    let old = table.expect(RING, 1).unwrap();
    let next = table.expect(after(RING), 2).unwrap();
    table.finish(old);
    assert!(!table.abandoned_timeout(|| 100, 5000));
    table.complete(RING, SUCCESS, 3);
    assert!(!table.abandoned_timeout(|| 5100, 5000));
    table.finish(next);
    assert!(!table.abandoned_timeout(|| 5200, 5000));
    assert!(table.abandoned_timeout(|| 10200, 5000));
    table.complete(next.entry, SUCCESS, 4);
    let reused = table.expect(next.entry, 2).unwrap();
    table.finish(reused);
    assert!(!table.abandoned_timeout(|| 20000, 5000));
}

#[test]
fn command_entry_alone_does_not_confirm_the_addressed_slot() {
    for owner in [0, 23] {
        let mut table = Commands::default();
        for returned in [6, 0, 7] {
            let ticket = table.expect(RING, owner).unwrap();
            table.complete(RING, SUCCESS, returned);
            let answer = table.finish(ticket).unwrap();
            assert_eq!(answer.confirmed_slot(Some(7), 8).ok(), (returned == 7).then_some(7));
            assert_eq!(answer.confirmed_slot(None, 8).ok(), (returned != 0).then_some(returned));
            assert!(answer.confirmed_slot(Some(0), 8).is_err());
        }
    }
}

#[test]
fn enable_slot_must_stay_inside_the_programmed_limit() {
    for (reported, limit) in [(8, 8), (64, 32), (32, 32), (255, 32), (1, 1), (0, 0)] {
        let enabled = slot_limit(reported);
        assert_eq!(enabled, limit);
        for slot in 0..=u8::MAX {
            let answer = Answer { code: SUCCESS, slot };
            let expected = (1..=limit).contains(&slot).then_some(slot);
            assert_eq!(answer.confirmed_slot(None, enabled).ok(), expected);
            assert_eq!(answer.confirmed_slot(Some(slot), enabled).ok(), expected);
        }
    }
}
