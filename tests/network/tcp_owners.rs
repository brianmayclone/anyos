//! rustc --edition=2021 --test tests/network/tcp_owners.rs
//! Native TCP list consumers with two thread IDs sharing their low byte.
extern crate alloc;
#[path = "../../libs/stdlib/src/net/connections.rs"]
mod connections;

mod sys {
    pub const THREAD_RECORD: usize = 80;
    pub fn threads() -> Option<Vec<u8>> {
        let mut buf = vec![0; 2 * THREAD_RECORD];
        for (row, tid, name) in [(0, 7u32, b"wrong"), (THREAD_RECORD, 0x1234_5607, b"right")] {
            buf[row..row + 4].copy_from_slice(&tid.to_le_bytes());
            buf[row + 8..row + 13].copy_from_slice(name);
        }
        Some(buf)
    }
}

mod raw {
    use std::cell::Cell;
    pub const SYS_TCP_LIST: u32 = 1;
    pub const SYS_TCP_LIST_EXT: u32 = 2;
    thread_local! { pub static LEGACY: Cell<bool> = const { Cell::new(false) }; }

    pub fn syscall3(call: u32, dest: u64, count: u64, stride: u64) -> u32 {
        assert_eq!((call, stride), (SYS_TCP_LIST_EXT, 20));
        list(call, dest, count)
    }

    pub fn syscall2(call: u32, dest: u64, count: u64) -> u32 {
        assert_eq!(call, SYS_TCP_LIST);
        list(call, dest, count)
    }

    fn list(call: u32, dest: u64, count: u64) -> u32 {
        if LEGACY.get() && call == SYS_TCP_LIST_EXT { return u32::MAX; }
        assert!(count >= 2);
        let stride = if call == SYS_TCP_LIST_EXT { 20 } else { 16 };
        // tcp_list supplies writable space for count records.
        let buf = unsafe { std::slice::from_raw_parts_mut(dest as *mut u8, 2 * stride) };
        let row = &mut buf[stride..];
        row[4..6].copy_from_slice(&8080u16.to_be_bytes());
        row[12] = 8;
        row[13] = 7;
        row[14..16].copy_from_slice(&321u16.to_le_bytes());
        if stride == 20 { row[16..].copy_from_slice(&0x1234_5607u32.to_le_bytes()); }
        2
    }
}

#[test]
fn same_low_byte_is_not_the_owner() {
    let list = connections::tcp_list();
    assert_eq!(list[1].owner_tid, 0x1234_5607);
    assert_eq!(list[1].recv_buf_len, 321);
    assert!(connections::program_listens("right", 8080));
    assert!(!connections::program_listens("wrong", 8080));
}

#[test]
fn old_kernel_still_lists_ports_without_guessing_an_owner() {
    raw::LEGACY.set(true);
    let list = connections::tcp_list();
    assert_eq!(list[1].local_port, 8080);
    assert_eq!(list[1].owner_tid, 0);
    assert!(!connections::program_listens("wrong", 8080));
}
