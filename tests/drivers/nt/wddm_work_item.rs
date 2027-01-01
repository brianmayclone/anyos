// SPDX-License-Identifier: MIT
//! Caller-owned NT work items after removal from the queue.
//! rustc +stable --edition 2021 --test tests/drivers/nt/wddm_work_item.rs -o build/wddm-work-item
#[path = "../../../drivers/nt/executive/work.rs"]
mod work;

const EDGE: u64 = 0x5a5a_a5a5_5a5a_a5a5;
const DEVICE: u64 = 0x0123_4567_89ab_cdef;

#[test]
fn work_item_fits_in_the_reported_space() {
    let size: extern "win64" fn() -> u32 = work::size;
    assert_eq!(size(), 0x20);
    let mut words = [EDGE; 6];
    let item = words.as_mut_ptr().wrapping_add(1).cast();
    unsafe {
        work::initialize(DEVICE, item);
        assert_eq!(words, [EDGE, DEVICE, 0, 0, 0, EDGE]);
        item.cast::<u64>().add(3).write(EDGE); // Prove teardown clears the reserved word too.
        work::uninitialize(item);
        assert_eq!(words, [EDGE, 0, 0, 0, 0, EDGE]);
        work::initialize(DEVICE + 1, item);
        assert_eq!(words, [EDGE, DEVICE + 1, 0, 0, 0, EDGE]);
    }
}
