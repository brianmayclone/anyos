//! Exercise production compositor dispatch with an isolated, blocking driver.
//! rustc --edition 2021 --test tests/graphics/compositor_deadline.rs
#![allow(dead_code)]
#![cfg_attr(target_os = "none", no_std, no_main)]
#[cfg(target_os = "none")]
extern crate anyos_std as os;
#[cfg(target_os = "none")]
pub use os::{ipc, println, process};
#[cfg(target_os = "none")]
os::entry!(main);
#[cfg(target_os = "none")]
fn main() {
    desktop_keeps_moving_and_discards_late_pixels();
    println!("DEADLINE PASS");
}
#[cfg(not(target_os = "none"))]
extern crate alloc;
extern crate self as anyos_std;
#[cfg(not(target_os = "none"))]
pub use std::println;
extern crate self as libgpu;

use core::sync::atomic::{AtomicU32, Ordering::SeqCst};
#[cfg(not(target_os = "none"))]
use std::time::{Duration, Instant};
#[path = "../../libs/libgpu/src/abi.rs"]
mod abi;
pub use abi::*;

static OFFSET: AtomicU32 = AtomicU32::new(0);
static OPENS: AtomicU32 = AtomicU32::new(0);
static DROPS: AtomicU32 = AtomicU32::new(0);
static PROBES: AtomicU32 = AtomicU32::new(0);
static MODE: AtomicU32 = AtomicU32::new(0);
static PRESENT: AtomicU32 = AtomicU32::new(1);
/// Stacks of threads that ended more than five seconds before anybody asked. The system has
/// forgotten such a thread, so nobody knows that its stack is free.
static LOST: AtomicU32 = AtomicU32::new(0);

fn now() -> u32 {
    #[cfg(target_os = "none")]
    {
        os::sys::uptime_ms()
    }
    #[cfg(not(target_os = "none"))]
    {
        static CLOCK: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
        CLOCK.get_or_init(Instant::now).elapsed().as_millis() as u32
    }
}
fn delay(ms: u32) {
    #[cfg(target_os = "none")]
    os::process::sleep(ms);
    #[cfg(not(target_os = "none"))]
    std::thread::sleep(Duration::from_millis(ms as u64));
}
pub mod sys {
    use super::*;
    pub fn uptime_ms() -> u32 {
        now().wrapping_add(OFFSET.load(SeqCst))
    }
}
#[cfg(not(target_os = "none"))]
pub mod process {
    use super::{sys::uptime_ms, LOST, SeqCst};
    pub static REFUSED: super::AtomicU32 = super::AtomicU32::new(0);
    /// Gives the time at which it ended
    pub struct Thread(Option<std::thread::JoinHandle<u32>>);
    impl Thread {
        pub fn spawn_with_stack(f: fn(), _: usize, _: &str) -> Result<Self, ()> {
            if super::MODE.load(SeqCst) == 7 {
                REFUSED.fetch_add(1, SeqCst);
                return Err(());
            }
            Ok(Self(Some(std::thread::spawn(move || {
                f();
                uptime_ms()
            }))))
        }
        fn collect(&mut self) {
            if let Some(t) = self.0.take() {
                let waits = !t.is_finished();
                let ended = t.join().unwrap();
                if !waits && uptime_ms().wrapping_sub(ended) > 5000 {
                    LOST.fetch_add(1, SeqCst);
                }
            }
        }
        pub fn try_join(&mut self) -> Option<u32> {
            if self.0.as_ref().is_some_and(|t| !t.is_finished()) {
                return None;
            }
            self.collect();
            Some(0)
        }
    }
    impl Drop for Thread {
        fn drop(&mut self) {
            self.collect();
        }
    }
}
#[cfg(not(target_os = "none"))]
pub mod ipc {
    use super::*;
    use std::sync::{Condvar, Mutex};
    static NEXT: AtomicU32 = AtomicU32::new(0);
    /// Each subscriber has its own, as in the kernel. Workers that were left behind go on waiting.
    static PENDING: Mutex<[bool; 256]> = Mutex::new([false; 256]);
    static SIGNAL: Condvar = Condvar::new();
    pub fn evt_chan_create(_: &str) -> u32 {
        1
    }
    pub fn evt_chan_subscribe(_: u32, _: u32) -> u32 {
        NEXT.fetch_add(1, SeqCst)
    }
    pub fn evt_chan_unsubscribe(_: u32, _: u32) {}
    pub fn evt_chan_emit_to(_: u32, id: u32, _: &[u32; 5]) {
        PENDING.lock().unwrap()[id as usize] = true;
        SIGNAL.notify_all();
    }
    pub fn evt_chan_poll(_: u32, id: u32, _: &mut [u32; 5]) -> bool {
        std::mem::take(&mut PENDING.lock().unwrap()[id as usize])
    }
    pub fn evt_chan_wait(_: u32, id: u32, ms: u32) {
        drop(
            SIGNAL
                .wait_timeout_while(
                    PENDING.lock().unwrap(),
                    Duration::from_millis(ms as u64),
                    |p| !p[id as usize],
                )
                .unwrap(),
        );
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum CompositionTarget {
    Virtual(u64),
    Card(u64),
}
impl CompositionTarget {
    pub fn current() -> Option<Self> {
        match PRESENT.load(SeqCst) {
            0 => None,
            1 => Some(Self::Virtual(1)),
            id => Some(Self::Card(id.into())),
        }
    }
}

pub struct Device2d(u32);
impl Device2d {
    pub fn open_vulkan_2d(_: CompositionTarget, _: &[u32], _: &[u32]) -> Option<Self> {
        OPENS.fetch_add(1, SeqCst);
        (MODE.load(SeqCst) != 6).then(|| Self(0))
    }
    fn resize(&mut self, _: u32, _: u32) -> bool {
        true
    }
    fn upload(&mut self, key: u32, pixels: &[u32], _: u32, _: u32) -> u32 {
        self.0 = pixels[0];
        key + 100
    }
    fn release(&mut self, _: u32) {}
    fn prefers_rect(&self, _: &Update2d) -> bool {
        true
    }
    fn replace(&mut self, handle: u32, pixels: &[u32], _: u32, _: u32) -> bool {
        self.0 = pixels[0];
        handle == 103
    }
    fn replace_rect(&mut self, key: u32, pixels: &[u32], rect: &Update2d) -> bool {
        self.replace(key, pixels, rect.width, rect.height)
    }
    fn render(&mut self, strips: &[Strip], _: &[Vertex], out: &mut [u32]) -> bool {
        assert_eq!(strips[0].texture, 103);
        out.fill(0xffff00ff);
        match MODE.load(SeqCst) {
            1 => {
                delay(450);
                true
            }
            6 => {
                delay(300);
                out.fill(self.0);
                true
            }
            2 => false, // service exited with a partially written image
            3 => {
                OFFSET.fetch_add(85, SeqCst);
                out.fill(self.0);
                true
            }
            _ => {
                out.fill(self.0);
                true
            }
        }
    }
}
impl Drop for Device2d {
    fn drop(&mut self) {
        delay(350);
        DROPS.fetch_add(1, SeqCst);
    }
}
mod compositor {
    pub mod glass {
        use super::super::*;
        pub struct GraphicsProgram;
        impl GraphicsProgram {
            pub fn blur(
                _: &mut [Option<Self>; 5],
                _: &mut Device2d,
                pixels: &mut [u32],
                _: u32,
                _: u32,
                _: u32,
            ) -> bool {
                pixels.fill(23);
                true
            }
            pub fn probe(_: &mut Device2d) -> Option<Self> {
                delay(300);
                PROBES.fetch_add(1, SeqCst);
                (PRESENT.load(SeqCst) == 4).then_some(Self)
            }
            pub fn render(
                &self,
                _: &mut Device2d,
                _: &[u32],
                pixels: &mut [u32],
                _: &[f32; 12],
            ) -> bool {
                if MODE.load(SeqCst) == 4 {
                    delay(450);
                } else {
                    pixels.fill(17);
                }
                true
            }
        }
    }
}
#[path = "../../system/compositor/compositor/src/compositor/card.rs"]
mod card;
#[derive(Default)]
struct Scene {
    discovery: card::Discovery,
    device: Option<card::Renderer>,
}
impl Scene {
    fn reset(&mut self, d: Option<card::Renderer>) {
        self.device = d;
    }
}
struct Glass;
impl Glass {
    fn reset_device(&mut self, _: &mut ()) {}
}
struct Compositor {
    gpu_scene: Scene,
    glass: Glass,
    layers: (),
}
impl Compositor {
    fn damage_all(&mut self) {}
}

#[test]
fn render_deadline() {
    desktop_keeps_moving_and_discards_late_pixels();
}

fn desktop_keeps_moving_and_discards_late_pixels() {
    for mode in [1, 2, 3, 4, 5] {
        let present = if mode >= 4 { mode } else { 1 };
        PRESENT.store(present, SeqCst);
        MODE.store(0, SeqCst);
        let mut c = Compositor {
            gpu_scene: Scene::default(),
            glass: Glass,
            layers: (),
        };
        c.check_renderer();
        assert!(c.gpu_scene.discovery.active().is_some(), "first frame must start discovery");
        let boot = now();
        while c.gpu_scene.device.is_none() {
            assert!(now().wrapping_sub(boot) < 3000);
            let before = now();
            c.check_renderer();
            assert!(now().wrapping_sub(before) < 250);
            delay(1);
        }
        // The slow probe finishes before publication, including a rejected
        // glass program in mode 5. Virtual devices skip the probe entirely.
        assert_eq!(PROBES.load(SeqCst), mode.saturating_sub(3));
        let d = c.gpu_scene.device.as_mut().unwrap();
        assert_eq!(d.glass_ready(), mode == 4);
        let texture = d.upload(3, &[7, 8], 2, 1);
        assert!(d.resize(2, 1));
        let strip = [Strip {
            texture,
            first: 0,
            count: 4,
            mode: MODE_COPY,
        }];
        let vertices = [[0.; 4]; 4];
        let mut out = [0; 2];
        assert!(d.render(&strip, &vertices, &mut out));
        assert_eq!(out, [7; 2]);
        assert!(d.blur(&mut out, 2, 1, 8));
        assert_eq!(out, [23; 2]);
        let patch = Update2d {
            width: 2,
            height: 1,
            x: 0,
            y: 0,
            w: 1,
            h: 1,
        };
        assert!(d.replace_rect(texture, &[9, 8], &patch));
        assert!(d.render(&strip, &vertices, &mut out));
        assert_eq!(out, [9; 2]);
        MODE.store(mode, SeqCst);
        d.begin();
        let start = now();
        if mode == 5 {
            PRESENT.store(0, SeqCst);
            OFFSET.fetch_add(1000, SeqCst);
            c.check_renderer();
        } else {
            if mode == 3 {
                assert!(d.render(&strip, &vertices, &mut out));
            }
            let ok = if mode == 4 {
                d.glass(
                    &[1, 2],
                    &mut out,
                    &[2., 1., 0., 0., 0., 0., 0., 0., 0., 0., 0., 0.],
                )
            } else {
                d.render(&strip, &vertices, &mut out)
            };
            assert!(!ok);
            c.check_renderer();
        }
        assert!(c.gpu_scene.device.is_none());
        let mut longest = now().wrapping_sub(start);
        if mode == 4 {
            // The desktop stays responsive even when the outstanding
            // operation has still not completed two seconds later.
            assert!(c.gpu_scene.discovery.hold(true));
            OFFSET.fetch_add(2001, SeqCst);
            assert!(!c.gpu_scene.discovery.hold(true));
            c.check_renderer();
        }
        let mut previous = now();
        let mut pointer = 0;
        while DROPS.load(SeqCst) < mode {
            assert!(now().wrapping_sub(start) < 3000);
            c.check_renderer();
            pointer += 1;
            delay(5);
            longest = longest.max(now().wrapping_sub(previous));
            previous = now();
        }
        // The inventory may briefly go missing when the service stops.
        // Seeing the same card again must not clear its failure.
        for retry in 0..5 {
            if mode != 5 {
                PRESENT.store(if retry == 1 { 0 } else { present }, SeqCst);
            }
            OFFSET.fetch_add(if mode == 4 { 1000 } else { 120_000 }, SeqCst);
            c.check_renderer();
            delay(5);
        }
        println!("mode={mode} longest_ms={} ticks={pointer}", longest);
        assert!(longest <= 250);
        assert!(pointer > 10);
        assert_eq!(out, [9; 2]);
        #[cfg(not(target_os = "none"))]
        if mode == 4 {
            MODE.store(7, SeqCst);
            for expected in [1, 2, 3, 3] {
                OFFSET.fetch_add(30_000, SeqCst);
                c.check_renderer();
                OFFSET.fetch_add(1000, SeqCst);
                c.check_renderer();
                assert_eq!(process::REFUSED.load(SeqCst), expected);
            }
        }
        assert_eq!(OPENS.load(SeqCst), mode);
        assert!(c.gpu_scene.device.is_none());
    }
    #[cfg(not(target_os = "none"))]
    {
        stacks_come_back();
        glass_recovers_after_a_timeout();
        delayed_surface_does_not_replace_the_next_frame();
        a_busy_card_still_finishes_frames();
    }
}

/// A card without Vulkan, and a desktop that draws once in a while only
#[cfg(not(target_os = "none"))]
fn stacks_come_back() {
    PRESENT.store(1, SeqCst);
    MODE.store(6, SeqCst);
    let before = OPENS.load(SeqCst);
    let mut c = Compositor { gpu_scene: Scene::default(), glass: Glass, layers: () };
    for _ in 0..8 {
        c.check_renderer();
        delay(50);
        OFFSET.fetch_add(120_000, SeqCst);
    }
    println!("tries={} lost={}", OPENS.load(SeqCst) - before, LOST.load(SeqCst));
    assert!(OPENS.load(SeqCst) - before >= 4, "it tries again");
    assert!(c.gpu_scene.device.is_none());
    assert_eq!(LOST.load(SeqCst), 0, "stacks of ended threads are lost");
}

/// Recheck a slow physical target, including the shader and its output.
/// Advancing the model clock does not advance a still running driver.
#[cfg(not(target_os = "none"))]
fn glass_recovers_after_a_timeout() {
    PRESENT.store(4, SeqCst);
    MODE.store(0, SeqCst);
    let mut c = Compositor { gpu_scene: Scene::default(), glass: Glass, layers: () };
    let opens = OPENS.load(SeqCst);
    let probes = PROBES.load(SeqCst);
    let drops = DROPS.load(SeqCst);
    let params = [2., 1., 0., 0., 0., 0., 0., 0., 0., 0., 0., 0.];
    for attempt in 1..=4 {
        let start = now();
        while c.gpu_scene.device.is_none() {
            assert!(now().wrapping_sub(start) < 2000, "missing attempt {attempt}");
            c.check_renderer();
            delay(2);
        }
        let device = c.gpu_scene.device.as_mut().unwrap();
        assert_eq!(PROBES.load(SeqCst), probes + attempt);
        assert!(device.glass_ready());
        MODE.store(0, SeqCst);
        let mut pixels = [0; 2];
        assert!(device.glass(&[1, 2], &mut pixels, &params));
        assert_eq!(pixels, [17; 2]);
        MODE.store(4, SeqCst);
        device.begin();
        assert!(!device.glass(&[1, 2], &mut pixels, &params));
        c.check_renderer();
        assert!(c.gpu_scene.device.is_none());
        OFFSET.fetch_add(2001, SeqCst);
        let start = now();
        while DROPS.load(SeqCst) < drops + attempt {
            assert!(now().wrapping_sub(start) < 2000);
            c.check_renderer();
            delay(2);
        }
        PRESENT.store(0, SeqCst);
        OFFSET.fetch_add(1000, SeqCst);
        c.check_renderer();
        PRESENT.store(4, SeqCst);
        OFFSET.fetch_add(24_000, SeqCst);
        c.check_renderer();
        delay(30);
        assert_eq!(OPENS.load(SeqCst), opens + attempt, "premature retry");
        OFFSET.fetch_add(5000, SeqCst);
    }
    for _ in 0..4 {
        OFFSET.fetch_add(120_000, SeqCst);
        c.check_renderer();
        delay(30);
    }
    assert_eq!(OPENS.load(SeqCst), opens + 4, "retry limit");
    assert!(c.gpu_scene.device.is_none());
}

#[cfg(not(target_os = "none"))]
fn delayed_surface_does_not_replace_the_next_frame() {
    PRESENT.store(4, SeqCst);
    MODE.store(0, SeqCst);
    let opens = OPENS.load(SeqCst);
    let mut c = Compositor { gpu_scene: Scene::default(), glass: Glass, layers: () };
    let strip = [Strip { texture: 3, first: 0, count: 4, mode: MODE_COPY }];
    let mut out = [8; 2];
    let params = [2., 1., 0., 0., 0., 0., 0., 0., 0., 0., 0., 0.];
    for mode in [1, 4, 0] {
        let start = now();
        while c.gpu_scene.device.is_none() {
            assert!(now().wrapping_sub(start) < 1700, "late reply must not retire the card");
            c.check_renderer();
            delay(3);
        }
        assert!(!c.gpu_scene.discovery.hold(true));
        let d = c.gpu_scene.device.as_mut().unwrap();
        assert_eq!(OPENS.load(SeqCst), opens + 1);
        assert!(d.glass_ready());
        assert!(d.resize(2, 1));
        assert_eq!(d.upload(3, &[42, 42], 2, 1), 3);
        MODE.store(mode, SeqCst);
        let ok = d.render(&strip, &[[0.; 4]; 4], &mut out);
        if mode == 1 {
            assert!(!ok);
            assert_eq!(out, [8; 2]);
            assert!(c.gpu_scene.discovery.hold(true));
            c.gpu_scene.discovery.draw_failed();
            c.gpu_scene.reset(None);
        } else {
            assert!(ok);
            assert_eq!(out, [42; 2]);
            // The frame after a late one got more time, the next one has the usual time.
            d.begin();
            assert_eq!(d.glass(&[1, 2], &mut out, &params), mode == 0);
            assert_eq!(out, if mode == 0 { [17; 2] } else { [42; 2] });
            c.check_renderer();
        }
    }
    // A lock or approval screen must be able to replace a held desktop.
    let d = c.gpu_scene.device.as_mut().unwrap();
    MODE.store(4, SeqCst);
    d.begin();
    assert!(!d.glass(&[1, 2], &mut out, &params));
    assert!(c.gpu_scene.discovery.hold(true));
    assert!(!c.gpu_scene.discovery.hold(false));
    assert!(!c.gpu_scene.discovery.draining());
    c.check_renderer();
    assert!(c.gpu_scene.device.is_none());
}

/// Each picture takes a card 300 ms because other programs keep it busy. It works, so the
/// desktop has to get pictures from it and must not go back to the processor.
#[cfg(not(target_os = "none"))]
fn a_busy_card_still_finishes_frames() {
    PRESENT.store(4, SeqCst);
    MODE.store(0, SeqCst);
    let mut c = Compositor { gpu_scene: Scene::default(), glass: Glass, layers: () };
    let strip = [Strip { texture: 3, first: 0, count: 4, mode: MODE_COPY }];
    let mut out = [0; 2];
    let (start, mut pictures, mut known) = (now(), 0, false);
    while pictures < 4 {
        assert!(now().wrapping_sub(start) < 9000, "{pictures} pictures of a card that works");
        c.check_renderer();
        let Some(d) = c.gpu_scene.device.as_mut() else {
            known = false;
            if MODE.load(SeqCst) == 6 {
                assert!(c.gpu_scene.discovery.hold(true), "the processor took over from a card that works");
            }
            delay(3);
            continue;
        };
        MODE.store(6, SeqCst);
        d.begin();
        assert!(d.resize(2, 1));
        if !core::mem::replace(&mut known, true) {
            assert_eq!(d.upload(3, &[42, 42], 2, 1), 3);
        }
        if d.render(&strip, &[[0.; 4]; 4], &mut out) {
            assert_eq!(out, [42; 2]);
            c.gpu_scene.discovery.presented();
            pictures += 1;
        } else {
            assert!(c.gpu_scene.discovery.hold(true), "the processor took over from a card that works");
            c.gpu_scene.reset(None);
            known = false;
        }
    }
    // A card that answers after 1950 ms leaves only 50 ms for the next frame.
    MODE.store(1, SeqCst);
    let d = c.gpu_scene.device.as_mut().unwrap();
    d.begin();
    assert!(!d.render(&strip, &[[0.; 4]; 4], &mut out));
    assert!(c.gpu_scene.discovery.hold(true));
    c.gpu_scene.reset(None);
    OFFSET.fetch_add(1300, SeqCst);
    delay(450);
    c.check_renderer();
    let d = c.gpu_scene.device.as_mut().expect("its answer came in time");
    assert!(d.resize(2, 1));
    assert_eq!(d.upload(3, &[42, 42], 2, 1), 3);
    d.begin();
    // Time that passes before the picture is sent counts as well.
    OFFSET.fetch_add(20, SeqCst);
    let begun = now();
    assert!(!d.render(&strip, &[[0.; 4]; 4], &mut out));
    assert!(now().wrapping_sub(begun) < 120, "the last picture stays longer than two seconds");
    c.gpu_scene.reset(None);
    OFFSET.fetch_add(50, SeqCst);
    assert!(!c.gpu_scene.discovery.hold(true));
    c.gpu_scene.reset(None);
    MODE.store(0, SeqCst);
}
