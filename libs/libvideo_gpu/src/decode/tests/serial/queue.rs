// SPDX-License-Identifier: MIT
use super::*;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Case {
    Success,
    DeviceLost,
    Timeout,
    BadStatus,
    QueryFailure,
    ConsumeError,
}

std::thread_local! {
    static CASE: Cell<Case> = const { Cell::new(Case::Success) };
}

fn check(name: &'static str, valid: bool) {
    event(Cmd::from_raw(1), name, valid);
}

unsafe extern "system" fn start(cmd: Cmd, info: *const vk::CommandBufferBeginInfo) -> vk::Result {
    event(
        cmd,
        "start",
        (*info).flags == vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT,
    );
    vk::Result::SUCCESS
}

unsafe extern "system" fn finish(cmd: Cmd) -> vk::Result {
    event(cmd, "finish", true);
    vk::Result::SUCCESS
}

unsafe extern "system" fn create(
    dev: vk::Device,
    info: *const vk::FenceCreateInfo,
    _: *const vk::AllocationCallbacks,
    fence: *mut vk::Fence,
) -> vk::Result {
    check("create", dev.as_raw() == 5 && (*info).flags.is_empty());
    *fence = vk::Fence::from_raw(7);
    vk::Result::SUCCESS
}

unsafe extern "system" fn submit(
    queue: vk::Queue,
    count: u32,
    info: *const vk::SubmitInfo,
    fence: vk::Fence,
) -> vk::Result {
    check(
        "submit",
        queue.as_raw() == 6
            && fence.as_raw() == 7
            && count == 1
            && (*info).command_buffer_count == 1
            && (*info)
                .p_command_buffers
                .as_ref()
                .is_some_and(|c| c.as_raw() == 1),
    );
    if CASE.with(Cell::get) == Case::DeviceLost {
        vk::Result::ERROR_DEVICE_LOST
    } else {
        vk::Result::SUCCESS
    }
}

unsafe extern "system" fn wait(
    dev: vk::Device,
    count: u32,
    fences: *const vk::Fence,
    all: vk::Bool32,
    timeout: u64,
) -> vk::Result {
    check(
        "wait",
        dev.as_raw() == 5
            && count == 1
            && (*fences).as_raw() == 7
            && all == vk::TRUE
            && timeout == 2_000_000_000,
    );
    if CASE.with(Cell::get) == Case::Timeout {
        vk::Result::TIMEOUT
    } else {
        vk::Result::SUCCESS
    }
}

unsafe extern "system" fn destroy(
    dev: vk::Device,
    fence: vk::Fence,
    _: *const vk::AllocationCallbacks,
) {
    check("destroy", dev.as_raw() == 5 && fence.as_raw() == 7);
}

unsafe extern "system" fn status(
    dev: vk::Device,
    pool: vk::QueryPool,
    first: u32,
    count: u32,
    size: usize,
    data: *mut c_void,
    stride: vk::DeviceSize,
    flags: vk::QueryResultFlags,
) -> vk::Result {
    let valid = dev.as_raw() == 5
        && pool.as_raw() == QUERY
        && first == 0
        && count == 1
        && size == 4
        && stride == 4
        && !data.is_null()
        && flags == vk::QueryResultFlags::WITH_STATUS_KHR;
    check("status", valid);
    if CASE.with(Cell::get) == Case::QueryFailure {
        return vk::Result::ERROR_OUT_OF_HOST_MEMORY;
    }
    if valid {
        data.cast::<vk::QueryResultStatusKHR>()
            .write(if CASE.with(Cell::get) == Case::BadStatus {
                vk::QueryResultStatusKHR::ERROR
            } else {
                vk::QueryResultStatusKHR::COMPLETE
            });
    }
    vk::Result::SUCCESS
}

fn dispatch(name: &CStr) -> *const c_void {
    match name.to_bytes() {
        b"vkBeginCommandBuffer" => start as *const c_void,
        b"vkEndCommandBuffer" => finish as *const c_void,
        b"vkCreateFence" => create as *const c_void,
        b"vkQueueSubmit" => submit as *const c_void,
        b"vkWaitForFences" => wait as *const c_void,
        b"vkDestroyFence" => destroy as *const c_void,
        b"vkGetQueryPoolResults" => status as *const c_void,
        _ => load(name),
    }
}

fn exercise(case: Case) {
    exercise_frames([case; 2]);
}

fn exercise_frames(cases: [Case; 2]) {
    let instance = unsafe { ash::Instance::load_with(dispatch, vk::Instance::from_raw(4)) };
    let device = unsafe { ash::Device::load_with(dispatch, vk::Device::from_raw(5)) };
    let (r, layout) = fixture();
    let mut q = crate::HevcQueue::new();
    assert!(!q.pending());
    assert_eq!(q.last_query(), None);
    for (idx, plan) in crate::sequence::test_plans().iter().enumerate() {
        let second = idx == 1;
        let case = cases[idx];
        CASE.with(|v| v.set(case));
        INTER.with(|v| v.set(Some(second)));
        let result = unsafe {
            q.execute(
                &device,
                &instance,
                vk::Queue::from_raw(6),
                Cmd::from_raw(1),
                &r,
                plan,
                &layout,
                || {
                    check("consume", true);
                    if case == Case::ConsumeError {
                        Err("consumer failed")
                    } else {
                        Ok(())
                    }
                },
            )
        };
        INTER.with(|v| v.set(None));
        let calls = LOG.with(|log| mem::take(&mut *log.borrow_mut()));
        assert_eq!(
            result.is_ok(),
            case == Case::Success,
            "{case:?} frame {idx}"
        );
        assert_eq!(
            q.pending(),
            matches!(case, Case::Timeout | Case::DeviceLost),
            "{case:?} frame {idx}"
        );
        if second && cases[0] != Case::Success {
            assert!(calls.is_empty(), "{case:?} dispatched {calls:?}");
            continue;
        }
        let query = match case {
            Case::Timeout | Case::DeviceLost => None,
            Case::QueryFailure => Some((vk::Result::ERROR_OUT_OF_HOST_MEMORY.as_raw(), None)),
            Case::BadStatus => Some((
                vk::Result::SUCCESS.as_raw(),
                Some(vk::QueryResultStatusKHR::ERROR.as_raw()),
            )),
            Case::Success | Case::ConsumeError => Some((
                vk::Result::SUCCESS.as_raw(),
                Some(vk::QueryResultStatusKHR::COMPLETE.as_raw()),
            )),
        };
        assert_eq!(q.last_query(), query, "{case:?} frame {idx}");
        let mut expected = std::vec!["start"];
        expected.extend(recording(second));
        expected.extend(["finish", "create", "submit"]);
        if case != Case::DeviceLost {
            expected.push("wait");
        }
        if !matches!(case, Case::DeviceLost | Case::Timeout) {
            expected.extend(["destroy", "status"]);
            if !matches!(case, Case::BadStatus | Case::QueryFailure) {
                expected.push("consume");
            }
        }
        assert_eq!(calls, expected, "{case:?} frame {idx}");
    }
}

#[test]
fn consumes_both_frames_after_completion_and_decode_status() {
    exercise(Case::Success);
}

#[test]
fn uncertain_completion_keeps_fence_and_blocks_next_frame() {
    exercise(Case::DeviceLost);
    exercise(Case::Timeout);
}

#[test]
fn rejected_decode_or_readback_blocks_next_frame_after_cleanup() {
    exercise(Case::BadStatus);
    exercise(Case::ConsumeError);
}

#[test]
fn previous_query_never_leaks_into_failed_frame() {
    for case in [
        Case::DeviceLost,
        Case::Timeout,
        Case::QueryFailure,
        Case::BadStatus,
    ] {
        exercise_frames([Case::Success, case]);
    }
}

mod buffer;
