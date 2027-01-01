// SPDX-License-Identifier: MIT
//! Host tests for USB Ethernet PHY polling during an OHCI receive.
#[path = "../../drivers/usb/cdc_ecm/refresh.rs"]
mod refresh;
#[path = "../../drivers/usb/poll_schedule.rs"]
mod poll_schedule;

#[test]
fn active_receive_keeps_class_and_port_polls_running() {
    use refresh::Refresh::*;
    for (completion, expected) in [
        (500, 500),
        (501, 501),
        (519, 519),
        (520, 520),
        (600, 600),
        (603, 610),
        (1490, 1490),
        (u32::MAX, 1500),
    ] {
        let mut poll = poll_schedule::Schedule::new(0);
        let mut now = 0;
        let mut next_class = 0;
        let mut next_port = 500;
        loop {
            let (classes, ports) = poll.due(now);
            assert!(now <= next_class && now <= next_port);
            assert_eq!(classes, now == next_class);
            assert_eq!(ports, now == next_port);
            if classes {
                next_class += 10;
            }
            if ports {
                next_port += 500;
            }
            let decision = refresh::schedule(0, now, 1000, || now < completion);
            if now == expected {
                assert_eq!(decision, Now);
                break;
            }
            // Once due, neither waiting phase should allow RX rearming.
            match now {
                0..=499 => assert_eq!(decision, Later),
                500..=519 => assert_eq!(decision, Drain),
                _ => assert_eq!(decision, Wait),
            }
            let delay = poll.sleep_ms(now, decision == Drain);
            assert!(delay > 0);
            if decision == Drain {
                assert_eq!(delay, 1);
            } else if now >= 600 {
                // The scheduler's short activity burst has expired.
                assert_eq!(delay, 10);
            }
            now += delay;
            assert!(now <= expected);
        }
    }
}
