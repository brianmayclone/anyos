//! The table of adapters: everyone has a lock of its own, and nobody reaches
//! one that is gone.
//! rustc --edition 2021 --test tests/network/adapter_places.rs && ./adapter_places
#![allow(dead_code)]
extern crate alloc;
mod sync {
    pub mod spinlock {
        pub struct Spinlock<T>(std::sync::Mutex<T>);
        impl<T> Spinlock<T> {
            pub const fn new(value: T) -> Self { Self(std::sync::Mutex::new(value)) }
            pub fn lock(&self) -> std::sync::MutexGuard<'_, T> { self.0.lock().unwrap() }
            pub fn try_lock(&self) -> Option<std::sync::MutexGuard<'_, T>> { self.0.try_lock().ok() }
        }
    }
}
pub trait NetworkDriver: Send {
    fn name(&self) -> &str;
    fn driver_name(&self) -> &str { self.name() }
    fn get_mac(&self) -> [u8; 6];
    fn link_up(&self) -> bool;
    fn is_enabled(&self) -> bool { true }
    fn place(&self) -> Option<(u8, u8, u8)> { None }
    fn retire(&mut self) -> bool;
    fn transmit(&mut self, data: &[u8]) -> bool;
}
#[path = "../../kernel/src/drivers/network/places.rs"]
mod places;
use places::{Places, PLACES, RADIO};
use std::sync::{atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst}, mpsc, Arc};
use std::time::Duration;

#[derive(Clone, Default)]
struct Watch {
    link: Arc<AtomicBool>,
    asked: Arc<AtomicUsize>,
    dropped: Arc<AtomicUsize>,
    stopped: Arc<AtomicBool>,
    /// Used after it was stopped
    late: Arc<AtomicBool>,
}
struct Card { mac: u8, name: &'static str, stops: bool, watch: Watch }
impl NetworkDriver for Card {
    fn name(&self) -> &str { self.name }
    fn get_mac(&self) -> [u8; 6] { [2, 0, 0, 0, 0, self.mac] }
    fn place(&self) -> Option<(u8, u8, u8)> { Some((self.mac, 0, 0)) }
    fn link_up(&self) -> bool { self.watch.asked.fetch_add(1, SeqCst); self.watch.link.load(SeqCst) }
    fn retire(&mut self) -> bool { self.watch.stopped.store(self.stops, SeqCst); self.stops }
    fn transmit(&mut self, _: &[u8]) -> bool {
        self.watch.late.fetch_or(self.watch.stopped.load(SeqCst), SeqCst);
        true
    }
}
impl Drop for Card { fn drop(&mut self) { self.watch.dropped.fetch_add(1, SeqCst); } }

fn card(mac: u8, link: bool) -> (Box<dyn NetworkDriver>, Watch) {
    let watch = Watch::default();
    watch.link.store(link, SeqCst);
    (Box::new(Card { mac, name: if mac % 2 == 0 { "even" } else { "odd" }, stops: mac < 100, watch: watch.clone() }), watch)
}
fn table() -> Places { Places::new(|d| d.is_enabled()) }
fn add(t: &Places, mac: u8, link: bool) -> Watch {
    let (card, watch) = card(mac, link);
    assert!(t.add(card, |_, _| {}).is_ok());
    watch
}
fn preferred(t: &Places) -> Option<u8> { t.with_preferred(|d| d.get_mac()[5]) }

#[test]
fn the_first_with_a_link_is_preferred() {
    let t = table();
    assert_eq!(preferred(&t), None);
    add(&t, 1, false);
    assert_eq!(preferred(&t), Some(1));
    add(&t, 2, true);
    add(&t, 3, true);
    assert_eq!(preferred(&t), Some(2));
    assert!(t.remove(|d| d.name == "even").is_some());
    assert_eq!(preferred(&t), Some(3), "one with a link comes before one without");
    assert!(t.remove(|_| false).is_none());
}

#[test]
fn a_slow_adapter_holds_up_only_its_own_users() {
    let t = Arc::new(table());
    add(&t, 1, true);
    add(&t, 2, true);
    let ((begun, wait), (go, hold)) = (mpsc::channel(), mpsc::channel::<()>());
    let other = t.clone();
    let slow = std::thread::spawn(move || other.with_mac([2, 0, 0, 0, 0, 2], |_| {
        begun.send(()).unwrap();
        hold.recv().unwrap();
    }));
    wait.recv().unwrap();
    // Each of these would wait for ever otherwise.
    let (done, finished) = mpsc::channel();
    let other = t.clone();
    std::thread::spawn(move || {
        assert_eq!(preferred(&other), Some(1));
        assert!(other.refresh(1) || true);
        assert!(other.seen(2).unwrap().link && other.serves("even"));
        // Whoever fetches frames does not even wait for the one in use.
        assert!(other.soon(2, |_| ()).is_none());
        assert_eq!(other.soon(1, |d| d.get_mac()[5]), Some(Some(1)));
        assert_eq!(other.soon(3, |_| ()), Some(None));
        assert!(other.prefer([2, 0, 0, 0, 0, 2], |_, _| {}));
        done.send(()).unwrap();
    });
    assert!(finished.recv_timeout(Duration::from_secs(5)).is_ok(), "held up by the other adapter");
    go.send(()).unwrap();
    slow.join().unwrap();
    assert_eq!(preferred(&t), Some(2));
}

#[test]
fn the_link_is_only_read_when_it_is_refreshed() {
    let t = table();
    let w = add(&t, 1, false);
    let asked = w.asked.load(SeqCst);
    w.link.store(true, SeqCst);
    for _ in 0..100 {
        assert!(!t.seen(1).unwrap().link);
        t.with_preferred(|d| d.transmit(&[]));
    }
    assert_eq!(w.asked.load(SeqCst), asked);
    assert!(t.refresh(1) && !t.refresh(1));
    assert!(t.seen(1).unwrap().link);
}

#[test]
fn removal_and_replacement_under_load() {
    let t = Arc::new(table());
    let stop = Arc::new(AtomicBool::new(false));
    add(&t, 1, true);
    let users: Vec<_> = (0..4).map(|n| {
        let (t, stop) = (t.clone(), stop.clone());
        std::thread::spawn(move || while !stop.load(SeqCst) {
            t.with_preferred(|d| d.transmit(&[]));
            t.with_mac([2, 0, 0, 0, 0, 2 + n % 2], |d| { assert_eq!(d.get_mac()[5], 2 + n % 2); d.transmit(&[]) });
            t.refresh(1 + n as usize % 3);
        })
    }).collect();
    let mut all = Vec::new();
    for round in 0..2000 {
        let mac = 2 + (round % 2) as u8;
        all.push(add(&t, mac, true));
        t.prefer([2, 0, 0, 0, 0, mac], |_, _| {});
        assert_eq!(preferred(&t), Some(mac));
        if round % 3 == 0 {
            // The same address again replaces it.
            all.push(add(&t, mac, true));
        }
        assert!(t.retire(|s| s.mac[5] == mac, |d| d.retire()).is_some());
        assert_eq!(preferred(&t), Some(1));
    }
    stop.store(true, SeqCst);
    users.into_iter().for_each(|u| u.join().unwrap());
    for w in &all {
        assert_eq!(w.dropped.load(SeqCst), 1, "each freed once");
        assert!(!w.late.load(SeqCst), "used after it was stopped");
    }
}

#[test]
fn one_that_cannot_stop_stays_in_use() {
    let t = table();
    let w = add(&t, 101, true);
    assert!(t.retire(|_| true, |d| d.retire()).is_none());
    assert_eq!((preferred(&t), w.dropped.load(SeqCst)), (Some(101), 0));
}

#[test]
fn an_adapter_is_stopped_without_a_lock() {
    let t = table();
    let (even, odd) = (add(&t, 2, true), add(&t, 3, true));
    let changed = t.retire(|s| s.name == "even", |d| {
        // Nobody reaches it, and the table and the other one are free.
        assert!(t.with_preferred(|_| ()).is_none());
        assert!(t.cable().is_some() && t.with_mac([2, 0, 0, 0, 0, 3], |d| d.transmit(&[])) == Some(true));
        d.retire()
    });
    assert_eq!(changed.unwrap().preferred.map(|s| s.mac[5]), Some(3));
    assert_eq!((preferred(&t), even.dropped.load(SeqCst), even.late.load(SeqCst)), (Some(3), 1, false));
    assert_eq!(odd.dropped.load(SeqCst), 0);
    assert!(t.retire(|s| s.name == "even", |_| panic!("it is gone")).is_none());
}
#[test]
fn one_that_is_unplugged_while_it_stops_does_not_come_back() {
    // The first can stop, the second cannot. What its adapter may still write
    // to is not freed.
    for (mac, freed) in [(2, 1), (102, 0)] {
        let t = table();
        let w = add(&t, mac, true);
        add(&t, 3, true);
        let changed = t.retire(|s| s.mac[5] == mac, |d| {
            let gone = t.remove(|s| s.place == Some((mac, 0, 0))).expect("found without its driver");
            assert_eq!(gone.preferred.map(|s| s.mac[5]), Some(3));
            d.retire()
        });
        assert_eq!((changed.is_some(), preferred(&t)), (freed == 1, Some(3)));
        assert!(!t.any(|s| s.mac[5] == mac));
        assert_eq!(w.dropped.load(SeqCst), freed);
    }
}
#[test]
fn one_that_is_replaced_while_it_stops_does_not_take_the_new_one_along() {
    let t = table();
    let old = add(&t, 2, true);
    let mut new = None;
    assert!(t.retire(|_| true, |d| { new = Some(add(&t, 2, true)); d.retire() }).is_some());
    assert_eq!((preferred(&t), old.dropped.load(SeqCst), new.unwrap().dropped.load(SeqCst)), (Some(2), 1, 0));
}

#[test]
fn the_others_hear_of_one_that_is_unplugged_while_it_stops() {
    // Not the preferred one, and it cannot be stopped.
    let t = table();
    add(&t, 3, true);
    let w = add(&t, 102, true);
    let changed = t.retire(|s| s.mac[5] == 102, |d| {
        let (driver, changed) = t.take(|s| s.place == Some((102, 0, 0))).expect("nobody would hear of it");
        assert!(driver.is_none() && changed.preferred.is_none());
        d.retire()
    });
    assert!(changed.is_none() && !t.any(|s| s.mac[5] == 102));
    assert_eq!((preferred(&t), w.dropped.load(SeqCst)), (Some(3), 0));
}

#[test]
fn a_full_table_gives_the_driver_back() {
    let t = table();
    for mac in 1..PLACES as u8 { add(&t, mac, true); }
    let (extra, w) = card(90, true);
    assert!(t.add(extra, |_, _| panic!("no name without a place")).is_err());
    assert_eq!((w.dropped.load(SeqCst), preferred(&t)), (1, Some(1)));
    // One with a known address still fits, and the radio has its own place.
    add(&t, 3, true);
    assert!(t.add_radio(card(80, true).0) && !t.add_radio(card(81, true).0));
    assert_eq!(t.preferred(), Some(1));
}

#[test]
fn radio_and_cable_change_places() {
    let t = table();
    add(&t, 1, true);
    assert!(t.add_radio(card(80, true).0));
    let mut told = None;
    t.choose(true, |s| told = s.map(|s| s.mac[5]));
    assert_eq!((told, t.preferred(), preferred(&t)), (Some(80), Some(RADIO), Some(80)));
    assert!(!t.remove_radio("even"), "in use");
    // A cable that comes meanwhile does not take over by itself.
    add(&t, 2, true);
    assert_eq!(preferred(&t), Some(80));
    t.choose(false, |_| {});
    assert_eq!(preferred(&t), Some(1));
    assert!(t.remove_radio("even") && !t.remove_radio("even"));
    let (driver, changed) = t.take(|s| s.place == Some((1, 0, 0))).unwrap();
    assert_eq!((driver.unwrap().get_mac()[5], changed.preferred.unwrap().mac[5]), (1, 2));
}

/// Like the driver of the USB adapters: one address for all its objects, the
/// one of whatever is plugged in.
struct Shared(Arc<AtomicUsize>);
impl NetworkDriver for Shared {
    fn name(&self) -> &str { "shared" }
    fn get_mac(&self) -> [u8; 6] { [0, 0, 0, 0, 0, self.0.load(SeqCst) as u8] }
    fn link_up(&self) -> bool { self.0.load(SeqCst) != 0 }
    fn retire(&mut self) -> bool { false }
    fn transmit(&mut self, _: &[u8]) -> bool { true }
}
#[test]
fn an_adapter_that_comes_back_replaces_its_old_driver() {
    let t = table();
    let plugged = Arc::new(AtomicUsize::new(7));
    for _ in 0..3 * PLACES {
        plugged.store(7, SeqCst);
        assert!(t.add(Box::new(Shared(plugged.clone())), |_, _| {}).is_ok());
        assert_eq!((1..PLACES).filter(|at| t.mac(*at).is_some()).count(), 1, "in the table twice");
        assert_eq!(preferred(&t), Some(7));
        // Pulled out, and noticed.
        plugged.store(0, SeqCst);
        (1..PLACES).for_each(|at| { t.refresh(at); });
    }
}

#[test]
fn an_adapter_comes_back_after_it_was_started_anew() {
    let t = table();
    let watch = add(&t, 2, true);
    add(&t, 3, true);
    let at = t.cable().unwrap();
    let back = t.outside(at, |d| {
        // Nobody waits for it, and nobody reaches it.
        assert!(t.with(at, |_| ()).is_none() && t.with_preferred(|_| ()).is_none());
        assert!(!t.refresh(at));
        assert_eq!(d.get_mac()[5], 2);
    });
    assert!(back.is_none());
    assert_eq!(preferred(&t), Some(2), "it keeps its role");
    assert_eq!(watch.dropped.load(SeqCst), 0);
    assert!(t.outside(PLACES - 1, |_| panic!("an empty place")).is_none());
}

#[test]
fn an_adapter_that_is_unplugged_while_it_starts_anew_does_not_return() {
    let t = table();
    add(&t, 2, true);
    add(&t, 3, true);
    let at = t.cable().unwrap();
    let back = t.outside(at, |_| assert!(t.take(|s| s.name == "even").unwrap().0.is_none()));
    assert_eq!(back.map(|d| d.get_mac()[5]), Some(2));
    assert_eq!(preferred(&t), Some(3), "the other one takes over");
    // Another one came into the place.
    let at = t.cable().unwrap();
    let back = t.outside(at, |_| {
        assert!(t.take(|s| s.name == "odd").unwrap().0.is_none());
        add(&t, 5, true);
        add(&t, 7, true);
    });
    assert_eq!(back.map(|d| d.get_mac()[5]), Some(3));
    assert!(preferred(&t).is_some_and(|p| p == 5 || p == 7));
}
