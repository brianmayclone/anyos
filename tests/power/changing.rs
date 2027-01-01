//! Boot with changing.asl. Start anywhere in the cycle and check a full turn.
#![no_std]
#![no_main]

anyos_std::entry!(main);

fn main() {
    let cycle = [
        (Some(1), Some(false), Some(1), Some(60)),
        (Some(1), Some(false), Some(1), Some(40)),
        (Some(1), Some(false), Some(1), None),
        (Some(0), Some(true), None, None),
        (Some(1), Some(true), Some(2), Some(50)),
    ];
    let mut last = None;
    let mut changes = 0;
    let mut confirmed = false;
    for _ in 0..400 {
        if let Some(p) = anyos_std::sys::power_sources() {
            assert_eq!(p.slots, 1);
            let reading = (p.present, p.plugged_in, p.state, p.percent);
            let step = cycle
                .iter()
                .position(|&s| s == reading)
                .expect("unexpected battery snapshot");
            if last != Some(step) {
                anyos_std::println!("Battery step {}", step);
                if let Some(prev) = last {
                    assert_eq!(step, (prev + 1) % cycle.len());
                    // The initial observation can come just before a change.
                    assert!(
                        changes == 0 || confirmed,
                        "CPU source missed a battery step"
                    );
                    changes += 1;
                }
                last = Some(step);
                confirmed = false;
            } else if changes > 0 && !confirmed {
                // Power and the CPU monitor publish independently. Check the
                // source inside a stable step, allowing the monitor to catch up.
                let mut data = [0; 40];
                assert_eq!(anyos_std::sys::sysinfo(25, &mut data), 40);
                let source = u32::from_le_bytes(data[12..16].try_into().unwrap());
                let expected = if step < 3 { 2 } else { 1 };
                let after = anyos_std::sys::power_sources().expect("battery slot disappeared");
                assert_eq!(after.slots, 1);
                let next = (after.present, after.plugged_in, after.state, after.percent);
                if source == expected && next == reading {
                    confirmed = true;
                    anyos_std::println!("CPU source {} at step {}", source, step);
                    if changes == cycle.len() {
                        anyos_std::println!("PASS battery cycle");
                        return;
                    }
                }
            }
        } else {
            assert!(last.is_none(), "battery slot disappeared");
        }
        anyos_std::process::sleep(250);
    }
    panic!("incomplete battery cycle");
}
