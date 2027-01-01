// SPDX-License-Identifier: MIT
//! Host calls through the same Win64 exports as a display driver.
//! rustc --edition 2021 --test tests/drivers/nt/etw.rs -o build/etw && build/etw
extern crate alloc;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicU8, AtomicUsize, Ordering::Relaxed};
use std::sync::Mutex;

mod context {
    use super::*;
    use std::sync::atomic::AtomicBool;
    pub static OWNER: AtomicUsize = AtomicUsize::new(0);
    pub static IRQL: AtomicU8 = AtomicU8::new(0);
    pub fn irql() -> u8 {
        IRQL.load(Relaxed)
    }
    pub struct Domain {
        pub etw: etw::Providers,
        pub stopped: AtomicBool,
    }
    impl Domain {
        pub const fn new() -> Self {
            Self {
                etw: etw::Providers::new(),
                stopped: AtomicBool::new(false),
            }
        }
        pub fn dead(&self) -> bool {
            self.stopped.load(Relaxed)
        }
    }
    pub static A: Domain = Domain::new();
    pub static B: Domain = Domain::new();
    pub fn domain() -> Option<&'static Domain> {
        match OWNER.load(Relaxed) {
            17 => Some(&A),
            18 => Some(&B),
            _ => None,
        }
    }
}
mod trace {
    use super::*;
    pub static EVENTS: Mutex<Vec<(usize, u32, usize)>> = Mutex::new(Vec::new());
    pub unsafe fn event(d: *const u8, count: u32, data: *const u8) -> u32 {
        EVENTS
            .lock()
            .unwrap()
            .push((d as usize, count, data as usize));
        0
    }
}
#[path = "../../../drivers/nt/etw.rs"]
mod etw;

type Notice = (u64, u32, u8, u64, u64, u64, u64);
static NOTICES: Mutex<Vec<Notice>> = Mutex::new(Vec::new());
extern "win64" fn enable(
    id: u64,
    action: u32,
    level: u8,
    any: u64,
    all: u64,
    filter: u64,
    ctx: u64,
) {
    NOTICES
        .lock()
        .unwrap()
        .push((id, action, level, any, all, filter, ctx));
}
macro_rules! export {
    ($name:literal,$($arg:ty),*) => {{
        std::mem::transmute::<u64,unsafe extern "win64" fn($($arg),*) -> u32>(
            etw::find($name).expect($name))
    }}
}

#[test]
fn providers_are_scoped_to_the_owner_and_registration() {
    const INVALID: u32 = 0xc000000d;
    const UNSUPPORTED: u32 = 0xc0000010;
    let guid = [0x2345678923456789u64, 0xabcdef01234567ef];
    let id = guid.as_ptr() as u64;
    let callback = enable as *const () as u64;
    let event = [9u64, 0];
    let d = event.as_ptr().cast::<u8>();
    let content = *b"hello";
    let parts = [[content.as_ptr() as u64, content.len() as u64]; 129];
    let data = parts.as_ptr().cast::<u8>();
    let mut a = 0;
    let mut b = 0;
    unsafe {
        let enabled: unsafe extern "win64" fn(u64, u8, u64) -> u8 =
            std::mem::transmute(etw::find("EtwProviderEnabled").unwrap());
        let register = export!("EtwRegister", u64, u64, u64, *mut u64);
        let unregister = export!("EtwUnregister", u64);
        let write = export!("EtwWrite", u64, *const u8, u64, u32, *const u8);
        let transfer = export!("EtwWriteTransfer", u64, *const u8, u64, u64, u32, *const u8);
        let set = export!("EtwSetInformation", u64, u32, *const u8, u32);

        assert_ne!(register(id, callback, 123, &mut a), 0);
        context::OWNER.store(17, Relaxed);
        assert_eq!(register(0, callback, 123, &mut a), INVALID);
        assert_eq!(register(id, callback, 123, null_mut()), INVALID);
        context::IRQL.store(2, Relaxed);
        assert_ne!(register(id, callback, 123, &mut a), 0);
        context::IRQL.store(0, Relaxed);
        assert_eq!(register(id, callback, 123, &mut a), 0);
        assert_ne!(a, 0);
        assert_eq!(register(id, callback, 234, &mut b), 0);
        assert_ne!(b, 0);
        assert_ne!(a, b);
        assert_eq!(write(a, d, 0, 1, data), 0);
        assert_eq!(transfer(b, d, 0, 0, 0, null()), 0);
        assert!(NOTICES.lock().unwrap().is_empty());
        assert!(trace::EVENTS.lock().unwrap().is_empty());
        assert_eq!(set(a, 0, data, 16), UNSUPPORTED);
        assert_ne!(write(0, d, 0, 0, null()), 0);
        assert_ne!(unregister(u64::MAX), 0);

        context::OWNER.store(18, Relaxed);
        assert_eq!(set(a, 0, data, 16), 0xc0000008);
        assert_ne!(unregister(a), 0);
        assert_eq!(write(a, d, 0, 0, null()), 0xc0000008);
        assert_eq!(transfer(b, d, 0, 0, 0, null()), 0xc0000008);
        context::B.stopped.store(true, Relaxed);
        assert_ne!(register(id, callback, 0, &mut a), 0);
        context::B.etw.end();
        context::OWNER.store(17, Relaxed);
        context::IRQL.store(2, Relaxed);
        assert_ne!(unregister(a), 0);
        context::IRQL.store(0, Relaxed);
        assert_eq!(unregister(a), 0);
        assert_ne!(unregister(a), 0);
        assert_ne!(write(a, d, 0, 1, data), 0);
        assert_eq!(write(b, d, 0, 1, data), 0);
        assert!(NOTICES.lock().unwrap().is_empty());

        context::A.etw.level.store(4, Relaxed);
        let mut active = 0;
        assert_eq!(register(id, callback, 345, &mut active), 0);
        assert_ne!(active, 0);
        assert_eq!(enabled(b, 0, 0), 0);
        assert_eq!(enabled(active, 0, 0), 1);
        assert_eq!(enabled(active, 4, u64::MAX), 1);
        assert_eq!(enabled(active, 5, 1), 0);
        let mut filtered = [0u8; 16];
        filtered[4] = 5;
        assert_eq!(write(active, filtered.as_ptr(), 0, 1, data), 0);
        assert_eq!(transfer(active, filtered.as_ptr(), 0, 0, 1, data), 0);
        assert!(trace::EVENTS.lock().unwrap().is_empty());
        filtered[4] = 4;
        assert_eq!(write(active, filtered.as_ptr(), 0, 1, data), 0);
        assert_eq!(trace::EVENTS.lock().unwrap().len(), 1);
        trace::EVENTS.lock().unwrap().clear();
        assert_ne!(active, a);
        assert_ne!(write(a, d, 0, 1, data), 0);
        assert_eq!(*NOTICES.lock().unwrap(), [(id, 1, 4, u64::MAX, 0, 0, 345)]);
        context::OWNER.store(18, Relaxed);
        assert_ne!(write(active, d, 0, 1, data), 0);
        assert_ne!(transfer(active, d, 0, 0, 0, null()), 0);
        assert_ne!(unregister(active), 0);
        context::OWNER.store(17, Relaxed);
        assert_eq!(write(active, null(), 0, 1, data), INVALID);
        assert_eq!(write(active, d, 0, 1, null()), INVALID);
        assert_eq!(transfer(active, d, 0, 0, 129, data), INVALID);
        assert!(trace::EVENTS.lock().unwrap().is_empty());
        assert_eq!(write(active, d, 0, 1, data), 0);
        assert_eq!(transfer(active, d, id, id, 128, data), 0);
        assert_eq!(
            *trace::EVENTS.lock().unwrap(),
            [
                (d as usize, 1, data as usize),
                (d as usize, 128, data as usize)
            ]
        );
        let mut handles = [0; 62];
        for handle in &mut handles {
            assert_eq!(register(id, 0, 0, handle), 0);
        }
        let mut untouched = 17;
        assert_eq!(register(id, 0, 0, &mut untouched), 0xc000009a);
        assert_eq!(untouched, 17);
        assert_eq!(unregister(handles[61]), 0);
        assert_eq!(register(id, 0, 0, &mut untouched), 0);
        assert_ne!(untouched, handles[61]);
        assert_eq!(enabled(handles[61], 0, 0), 0);
        context::A.etw.end();
        assert_ne!(register(id, callback, 0, &mut a), 0);
        assert_eq!(enabled(active, 0, 0), 0);
        assert_ne!(write(active, d, 0, 1, data), 0);
        assert_ne!(unregister(b), 0);
        assert_ne!(unregister(active), 0);
        assert_eq!(trace::EVENTS.lock().unwrap().len(), 2);
    }
}
