//! Saving beside the game, with a slow disk.
extern crate alloc;
extern crate self as anyos_std;

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::*};
use std::time::{Duration, Instant};

pub mod process {
    pub struct Thread(Option<std::thread::JoinHandle<()>>);
    impl Thread {
        pub fn spawn_with_stack(entry: fn(), _stack: usize, _name: &str) -> Result<Self, ()> {
            if crate::NO_THREADS.load(super::SeqCst) {
                return Err(());
            }
            Ok(Self(Some(std::thread::spawn(entry))))
        }
    }
    impl Drop for Thread {
        fn drop(&mut self) {
            self.0.take().unwrap().join().unwrap();
        }
    }
    pub fn sleep(ms: u32) {
        std::thread::sleep(std::time::Duration::from_millis(ms as u64));
    }
}

mod save {
    use super::*;
    pub struct WorldSnapshot(pub u32);
    pub fn save_world_snapshot(s: &WorldSnapshot) -> bool {
        assert!(!INSIDE.swap(true, SeqCst), "two at once");
        std::thread::sleep(Duration::from_millis(300));
        INSIDE.store(false, SeqCst);
        LAST.store(s.0, SeqCst);
        s.0 != 13
    }
}

#[path = "../../apps/forger/src/saver.rs"]
mod saver;
use save::WorldSnapshot;

static INSIDE: AtomicBool = AtomicBool::new(false);
static NO_THREADS: AtomicBool = AtomicBool::new(false);
static LAST: AtomicU32 = AtomicU32::new(0);

// One test, as there is one desk.
#[test]
fn a_slow_disk_does_not_stop_the_game() {
    let start = Instant::now();
    saver::begin(WorldSnapshot(1));
    assert!(start.elapsed() < Duration::from_millis(150), "the game waited");
    assert!(saver::busy());
    assert_eq!(saver::outcome(), None);
    assert_eq!(saver::settle(), Some(true));
    assert_eq!(LAST.load(SeqCst), 1);
    assert_eq!(saver::outcome(), None, "told once");
    // One after the other, in order.
    saver::begin(WorldSnapshot(2));
    saver::begin(WorldSnapshot(3));
    assert_eq!(LAST.load(SeqCst), 2);
    assert_eq!(saver::settle(), Some(true));
    assert_eq!(LAST.load(SeqCst), 3);
    // A failure is told.
    saver::begin(WorldSnapshot(13));
    assert_eq!(saver::settle(), Some(false));
    // Small files wait for their turn and do not hide how a world went.
    fn text(name: &str, text: &str) -> bool {
        assert_eq!((name, text), ("names.txt", "Runa"));
        std::thread::sleep(Duration::from_millis(300));
        LAST.store(77, SeqCst);
        false
    }
    saver::begin(WorldSnapshot(13));
    assert!(!saver::begin_text(text, "names.txt", "Runa".into()));
    while saver::busy() {}
    assert!(!saver::begin_text(text, "names.txt", "Runa".into()));
    assert_eq!(saver::outcome(), Some(false));
    let start = Instant::now();
    assert!(saver::begin_text(text, "names.txt", "Runa".into()));
    assert!(start.elapsed() < Duration::from_millis(150), "the game waited");
    assert_eq!(saver::settle(), Some(true));
    assert_eq!(LAST.load(SeqCst), 77);
    // Without a thread it takes longer, but nothing is lost.
    NO_THREADS.store(true, SeqCst);
    saver::begin(WorldSnapshot(4));
    assert_eq!(saver::outcome(), Some(true));
    assert_eq!(LAST.load(SeqCst), 4);
}
