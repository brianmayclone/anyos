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
                    changes += 1;
                    if changes == cycle.len() {
                        anyos_std::println!("PASS battery cycle");
                        return;
                    }
                }
                last = Some(step);
            }
        } else {
            assert!(last.is_none(), "battery slot disappeared");
        }
        anyos_std::process::sleep(250);
    }
    panic!("incomplete battery cycle");
}
