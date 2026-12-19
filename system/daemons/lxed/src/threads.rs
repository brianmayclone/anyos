use anyos_std::debug::{thread_info_ex, ThreadInfoEx};

pub(crate) fn is_thread_alive(tid: u32) -> bool {
    // A snapshot of the first 256 threads can omit a live lease owner on a
    // busy desktop. Stopped threads can resume and still own their leases.
    let mut info = ThreadInfoEx::default();
    thread_info_ex(tid, &mut info) && info.state != 3
}
