// SPDX-License-Identifier: MIT
//! Two clients of one simulated adapter. The engine runs on a single thread,
//! as in the host fixture. Both queues hold work before either may start.
use super::*;

extern "C" {
    fn gpusim_live_allocations() -> u32;
}

#[test]
fn two_programs_share_the_display() {
    let _card = CARD_LOCK.lock().unwrap();
    for large in [0, 1, 0, 1] {
        unsafe { (gpusim_large, gpusim_shared, gpusim_virtual, gpusim_hidden) = (large, 0, 0, 0) };
        cycle();
    }
}

fn cycle() {
    let mut test = Test::start();
    let mut screen = test.engine.add_screen(Mode {
        width: 64, height: 32, refresh: (60, 1), source: 0, node: 0,
    }).unwrap();
    let gate = test.engine.add_fence(0).unwrap();
    let clients = [0, 1].map(|i| {
        let id = test.programs[i].id;
        let pixels = test.create(id, 1, 1).unwrap();
        test.engine.want(id, pixels).unwrap();
        let address = test.engine.map(id, pixels, 0, PAGE, 0, true).unwrap();
        (pixels, address, test.engine.add_fence(0).unwrap())
    });
    assert!(unsafe { gpusim_live_allocations() } >= 4);
    let mut frame = vec![0; 2048];
    let mut shown = vec![0; frame.len()];
    for round in 1..=8 {
        let mut jobs = Vec::new();
        let colors = [0xff112200 | round as u32, 0xffcc8800 | round as u32];
        for i in [0, 1] {
            let Program { id, context, .. } = test.programs[i];
            let (_, address, done) = clients[i];
            test.engine.push(id, context, Item::Wait { fence: gate, value: round }).unwrap();
            let color = u64::from(colors[i]);
            jobs.push(test.begin_line(i, Line {
                kind: FILL, count: 1, a: 0, b: address, c: (color << 32) | color,
            }));
            test.engine.push(id, context, Item::Signal { fence: done, value: round }).unwrap();
        }
        assert_ne!(jobs[0], jobs[1]);
        assert!(test.engine.poll().is_empty());
        for (i, (pixels, _, done)) in clients.into_iter().enumerate() {
            if round > 1 {
                let previous = unsafe { std::slice::from_raw_parts(test.seen(pixels, 0), 1024) };
                assert_eq!(previous, &frame[i * 1024..][..1024], "changed before release");
            }
            assert_eq!(test.engine.fence(done), Some(round - 1));
        }
        test.engine.signal(gate, round).unwrap();
        for _ in 0..32 {
            for (job, result) in test.engine.poll() {
                assert_eq!(result, Outcome::Done);
                jobs.remove(jobs.iter().position(|&id| id == job).expect("unique completion"));
            }
            if jobs.is_empty() { break; }
        }
        assert!(jobs.is_empty(), "incomplete frame {round}");
        // Compose the actual output pages as two horizontal bands.
        for (i, (pixels, _, done)) in clients.into_iter().enumerate() {
            assert_eq!(test.engine.fence(done), Some(round));
            let page = unsafe { std::slice::from_raw_parts(test.seen(pixels, 0), 1024) };
            assert!(page.iter().all(|&p| p == colors[i]), "client {i}, frame {round}");
            frame[i * 1024..][..1024].copy_from_slice(page);
        }
        assert!(test.engine.draw_screen(&mut screen, &frame, &[[0, 0, 64, 32]]).unwrap());
        test.engine.read_screen(&mut screen, &mut shown).unwrap();
        assert_eq!(shown, frame);
        assert!(matches!(test.engine.poll().as_slice(), [(_, Outcome::Done)]));
    }
    test.engine.remove_screen(screen);
    test.engine.remove_fence(gate);
    for (program, (pixels, address, done)) in test.programs.into_iter().zip(clients) {
        test.engine.remove_fence(done);
        test.engine.remove_context(program.id, program.context);
        for (id, at) in [(pixels, address), program.commands] {
            test.engine.unmap(program.id, at, PAGE).unwrap();
            test.engine.release(program.id, id).unwrap();
            test.engine.remove_allocation(program.id, id).unwrap();
        }
        test.engine.remove_program(program.id);
    }
    assert!(test.engine.poll().is_empty());
    assert!(!test.engine.off());
    test.engine.stop();
    let stop: extern "win64" fn(u64) -> u32 =
        unsafe { core::mem::transmute(test.driver.get(Function::StopDevice).unwrap()) };
    assert_eq!(stop(1), 0);
    assert_eq!(unsafe { gpusim_live_allocations() }, 0);
    assert_eq!((MAPPED.get(), unsafe { gpusim_windows }), (0, 0));
    assert!(NOTICES.with_borrow(|n| n.is_empty()));
}
