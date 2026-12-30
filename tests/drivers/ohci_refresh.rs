// SPDX-License-Identifier: MIT
//! Host tests for USB Ethernet PHY polling during an OHCI receive.
#[path = "../../drivers/usb/cdc_ecm/refresh.rs"]
mod refresh;
#[path = "../../drivers/usb/poll_schedule.rs"]
mod poll_schedule;

#[test]
fn active_receive_keeps_class_and_port_polls_running() {
    use refresh::Refresh::*;
    for (completion, expected) in [(500, 500), (501, 501), (519, 519), (u32::MAX, 520)] {
        let mut poll = poll_schedule::Schedule::new(0);
        let mut now = 0;
        loop {
            let (classes, ports) = poll.due(now);
            assert_eq!(classes, now % 10 == 0);
            assert_eq!(ports, now == 500);
            let decision = refresh::schedule(0, now, 1000, || now < completion);
            if decision == Now {
                assert_eq!(now, expected);
                break;
            }
            let delay = poll.sleep_ms(now, decision == Drain);
            assert_eq!(delay, if now < 500 { 10 } else { 1 });
            now += delay;
            assert!(now <= 520);
        }
    }
}
