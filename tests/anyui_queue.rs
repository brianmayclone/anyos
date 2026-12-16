//! Exercise the actual AnyUI command queue without a display server.
#[path = "../libs/libanyui/src/marshal/queue.rs"]
mod queue;
use queue::Queue;

#[test]
fn wait_only_when_empty_and_wake_once() {
    let queue = Queue::<u32, 3>::new();
    assert_eq!(queue.push(10), Ok(None));
    assert!(!queue.prepare_wait((1, 2)));
    assert_eq!(queue.pop(), Some(10));
    assert!(queue.prepare_wait((1, 2)));
    assert_eq!(queue.push(20), Ok(Some((1, 2))));
    assert_eq!(queue.push(30), Ok(None));
    assert_eq!(queue.push(40), Err(40));
    queue.end_wait();
    assert_eq!(queue.pop(), Some(20));
    assert_eq!(queue.pop(), Some(30));
    assert_eq!(queue.pop(), None);
    assert!(queue.prepare_wait((3, 4)));
    queue.end_wait();
    assert_eq!(queue.push(50), Ok(None));
}

#[test]
fn producers_racing_wait_never_leave_work_asleep() {
    let queue = Queue::<(usize, u32), 16>::new();
    let (wake, inbox) = std::sync::mpsc::channel();
    std::thread::scope(|scope| {
        for producer in 0..4 {
            let tx = wake.clone();
            let q = &queue;
            scope.spawn(move || {
                for n in 0..4096 {
                    loop {
                        match q.push((producer, n)) {
                            Ok(w) => {
                                if let Some(dest) = w {
                                    tx.send(dest).unwrap();
                                }
                                break;
                            }
                            Err(_) => std::thread::yield_now(),
                        }
                    }
                }
            });
        }
        let mut next = [0; 4];
        while next != [4096; 4] {
            if queue.prepare_wait((3, 4)) {
                let signal = inbox
                    .recv_timeout(std::time::Duration::from_secs(2))
                    .unwrap();
                queue.end_wait();
                assert_eq!(signal, (3, 4));
            }
            while let Some((producer, n)) = queue.pop() {
                assert_eq!(next[producer], n);
                next[producer] += 1;
            }
        }
    });
}
