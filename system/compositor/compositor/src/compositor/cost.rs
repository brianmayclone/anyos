//! Test-build timings. Worker intervals are nested inside composition.
//! Each field reports totals since the last sample, in milliseconds.
use anyos_std::sys::uptime_ms;
use core::sync::atomic::{AtomicU64, Ordering::Relaxed};

pub(crate) struct Meter(AtomicU64);
pub(crate) struct Span(&'static Meter, u32);

impl Meter {
    pub(crate) fn start(&'static self) -> Span {
        Span(self, uptime_ms())
    }

    pub(crate) fn add(&self, n: usize) {
        self.0.fetch_add(n as u64, Relaxed);
    }
}

impl Drop for Span {
    fn drop(&mut self) {
        self.0.add(uptime_ms().wrapping_sub(self.1) as usize);
    }
}

macro_rules! meters {
    ($($name:ident),+) => {
        $(pub(crate) static $name: Meter = Meter(AtomicU64::new(0));)+

        pub(crate) fn report() {
            anyos_std::println!(concat!("DESKTOP_STEPS", $(" ", stringify!($name), "={}"),+),
                $($name.0.swap(0, Relaxed)),+);
        }
    };
}

meters!(COMPOSE_MS, REGIONS, WORK_MS, APPLY_MS, UPLOADS, PATCHES, RELEASES,
    RESIZE_MS, DRAW_MS, FILTER_MS, FILTERS, BACK_COPY_MS, PUBLISH_MS);
