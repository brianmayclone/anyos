// SPDX-License-Identifier: MIT
//! Display service unload requests through the Win64 entry point.
use std::cell::{Cell, RefCell};
thread_local! {
    static TRACE: Cell<bool> = const { Cell::new(false) };
    static LOG: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}
#[macro_export]
macro_rules! serial_println {
    ($($arg:tt)*) => { crate::LOG.with(|log| log.borrow_mut().push(format!($($arg)*))) }
}
mod objects {
    pub unsafe fn unicode(name: *const u8) -> String {
        let n = name.cast::<u16>().read_unaligned() as usize / 2;
        let p = name.add(8).cast::<*const u16>().read_unaligned();
        String::from_utf16(std::slice::from_raw_parts(p, n)).unwrap()
    }
}
mod trace {
    pub fn on() -> bool {
        crate::TRACE.get()
    }
}

#[path = "../../../drivers/nt/wddm"]
mod wddm {
    use super::*;
    #[path = "unload.rs"]
    mod unload;

    fn call(name: &str) -> u32 {
        let units: Vec<_> = name.encode_utf16().collect();
        let size = (units.len() * 2) as u64;
        let service = [size | size << 16, units.as_ptr() as u64];
        unsafe { unload::unload(service.as_ptr().cast()) }
    }

    #[test]
    fn malformed_names_never_read_a_payload() {
        TRACE.set(true);
        for service in [
            [2u64 | (2 << 16), 0],
            [1 | (2 << 16), 1],
            [4 | (2 << 16), 1],
        ] {
            let _ = unsafe { unload::unload(service.as_ptr().cast()) };
            assert_eq!(
                LOG.take(),
                ["NT display: ZwUnloadDriver would return 0xc000000d"]
            );
        }
    }

    #[test]
    fn trace_does_not_change_the_reply_or_log_paths() {
        for trace in [false, true] {
            TRACE.set(trace);
            for name in [
                r"\Registry\Machine\System\CurrentControlSet\Services\DXGKrnl",
                "Other",
                "",
            ] {
                assert_eq!(call(name), 0);
            }
            assert_eq!(unsafe { unload::unload(core::ptr::null()) }, 0);
            let log = LOG.take();
            if trace {
                assert_eq!(
                    log,
                    [0xc0000010u32, 0xc0000034, 0xc000000d, 0xc000000d]
                        .map(|code| format!("NT display: ZwUnloadDriver would return {code:#x}"))
                );
            } else {
                assert!(log.is_empty());
            }
        }
    }
}
