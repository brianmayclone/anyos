// SPDX-License-Identifier: MIT
//! Registration, capacity and cleanup of driver-local callbacks. No delivery.
use super::{context, notifications::{find, Table}, INVALID, OK};

const BAD_STATE: u32 = 0xc000_0184;
const DEVICE: u64 = 47;
const ROUTINE: u64 = 0x1234;

type Register = extern "win64" fn(u64) -> u32;
type Unregister = extern "win64" fn(u64);
type Process = extern "win64" fn(u64, u8) -> u32;

fn shutdown() -> (Register, Unregister) {
    unsafe {
        (
            core::mem::transmute::<u64, Register>(find("IoRegisterShutdownNotification").unwrap()),
            core::mem::transmute::<u64, Unregister>(find("IoUnregisterShutdownNotification").unwrap()),
        )
    }
}

fn process() -> Process {
    unsafe { core::mem::transmute(find("PsSetCreateProcessNotifyRoutineEx").unwrap()) }
}

#[test]
fn process_registration_rejects_bad_requests_without_changing_the_list() {
    let change = process();
    let domain = context::domain().unwrap();
    assert_eq!(change(0, 0), INVALID);
    assert_eq!(change(0, 1), INVALID);
    assert_eq!(change(ROUTINE, 1), INVALID);
    assert_eq!(change(ROUTINE, 0), OK);
    assert_eq!(change(ROUTINE, 0), INVALID);
    for level in [1, 2] {
        context::LEVEL.set(level);
        assert_eq!(change(ROUTINE + 1, 0), BAD_STATE);
        assert_eq!(change(ROUTINE, 1), BAD_STATE);
    }
    context::LEVEL.set(0);
    assert_eq!(domain.registrations.lock().counts(), (0, 1));
    assert_eq!(change(ROUTINE, 1), OK);
    assert_eq!(change(ROUTINE, 1), INVALID);
    assert_eq!(domain.registrations.lock().counts(), (0, 0));
    assert_eq!(find("IoRegisterPlugPlayNotification"), None);
}

#[test]
fn process_slots_are_reusable_after_reaching_the_limit() {
    let change = process();
    let domain = context::domain().unwrap();
    for i in 0..64 {
        assert_eq!(change(ROUTINE + i, 0), OK);
    }
    assert_eq!(change(ROUTINE + 64, 0), INVALID);
    assert_eq!(domain.registrations.lock().counts(), (0, 64));
    assert_eq!(change(ROUTINE + 23, 1), OK);
    assert_eq!(change(ROUTINE + 64, 0), OK);
    assert_eq!(change(ROUTINE + 23, 1), INVALID);
    assert_eq!(domain.registrations.lock().counts(), (0, 64));
    domain.stop();
    assert_eq!(domain.registrations.lock().counts(), (0, 0));
}

#[test]
fn shutdown_registration_is_unique_until_unregistered() {
    let (register, unregister) = shutdown();
    let domain = context::domain().unwrap();
    assert_eq!(register(0), INVALID);
    context::LEVEL.set(1);
    assert_eq!(register(DEVICE), BAD_STATE);
    context::LEVEL.set(0);
    assert_eq!(register(DEVICE), OK);
    assert_eq!(register(DEVICE), INVALID);
    unregister(DEVICE + 1);
    assert_eq!(domain.registrations.lock().counts(), (1, 0));
    unregister(DEVICE);
    assert_eq!(domain.registrations.lock().counts(), (0, 0));
    assert_eq!(register(DEVICE), OK);
    unregister(DEVICE);
}

#[test]
fn domain_stop_clears_only_its_own_registrations() {
    let (register, unregister) = shutdown();
    let change = process();
    let first = context::domain().unwrap();
    assert_eq!(Table::default().counts(), (0, 0));
    assert_eq!(register(DEVICE), OK);
    assert_eq!(change(ROUTINE, 0), OK);

    context::CURRENT.set(Some(Default::default()));
    let second = context::domain().unwrap();
    assert_eq!(second.registrations.lock().counts(), (0, 0));
    unregister(DEVICE);
    assert_eq!(change(ROUTINE, 1), INVALID);
    assert_eq!(first.registrations.lock().counts(), (1, 1));
    assert_eq!(register(DEVICE), OK);
    assert_eq!(change(ROUTINE, 0), OK);
    first.stop();
    assert_eq!(first.registrations.lock().counts(), (0, 0));
    assert_eq!(second.registrations.lock().counts(), (1, 1));
    second.stop();
    assert_eq!(register(DEVICE), BAD_STATE);
    assert_eq!(change(ROUTINE, 0), BAD_STATE);
    assert_eq!(second.registrations.lock().counts(), (0, 0));
}

#[test]
fn deleted_device_address_can_be_reused_without_losing_other_entries() {
    let (register, unregister) = shutdown();
    let change = process();
    let domain = context::domain().unwrap();
    assert_eq!(register(DEVICE), OK);
    assert_eq!(register(DEVICE + 1), OK);
    assert_eq!(change(DEVICE, 0), OK);
    context::LEVEL.set(2);
    super::notifications::forget(DEVICE);
    context::LEVEL.set(0);
    assert_eq!(domain.registrations.lock().counts(), (1, 1));
    assert_eq!(register(DEVICE), OK);
    assert_eq!(register(DEVICE + 1), INVALID);
    assert_eq!(change(DEVICE, 1), OK);
    unregister(DEVICE);
    unregister(DEVICE + 1);
    assert_eq!(domain.registrations.lock().counts(), (0, 0));
}
