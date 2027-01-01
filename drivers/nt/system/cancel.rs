// SPDX-License-Identifier: MIT
//! Win64 IRP cancellation for the system resolver. At DISPATCH_LEVEL the
//! driver domain does not give another thread a turn (context::leave_loop,
//! context::outside). The logical cancel lock needs no kernel spinlock.
use super::{context, field, set};
use core::sync::atomic::{AtomicU64, AtomicU8, Ordering};

const DISPATCH: u8 = 2;
const HEADER: usize = 0xd0;
const STACK: usize = 0x48;
const CANCEL: usize = 0x44;
const CANCEL_IRQL: usize = 0x45;
const CANCEL_ROUTINE: usize = 0x68;

pub(super) unsafe extern "win64" fn acquire(previous: *mut u8) {
    if !previous.is_null() {
        previous.write(context::raise(DISPATCH));
    }
}

pub(super) extern "win64" fn release(previous: u8) {
    context::lower(previous);
}

// The initial position is one beyond the last stack location. Only read
// a device from a current location inside this packet's stack.
unsafe fn current_device(irp: *mut u8, size: usize) -> u64 {
    let count = field::<u8>(irp, 0x42);
    let at = field::<u8>(irp, 0x43);
    if at == 0 || at > count || HEADER + usize::from(at) * STACK > size {
        return 0;
    }
    let offset = HEADER + usize::from(at - 1) * STACK;
    if field::<u64>(irp, 0xb8) != irp.add(offset) as u64 {
        return 0;
    }
    field(irp, offset + 0x28)
}

pub(super) unsafe extern "win64" fn cancel(irp: *mut u8) -> u8 {
    if irp.is_null() || !irp.cast::<AtomicU64>().is_aligned() {
        return 0;
    }
    let size = usize::from(field::<u16>(irp, 2));
    if size < HEADER {
        return 0;
    }
    let previous = context::raise(DISPATCH);
    AtomicU8::from_ptr(irp.add(CANCEL)).store(1, Ordering::SeqCst);
    // IoSetCancelRoutine is an interlocked exchange in the driver. Only
    // the caller that takes the pointer may invoke it.
    let routine = AtomicU64::from_ptr(irp.add(CANCEL_ROUTINE).cast()).swap(0, Ordering::SeqCst);
    if routine == 0 {
        release(previous);
        return 0;
    }
    set(irp, CANCEL_IRQL, previous);
    let device = current_device(irp, size);
    let run: unsafe extern "win64" fn(u64, *mut u8) = core::mem::transmute(routine);
    // The routine releases the logical lock with Irp->CancelIrql and
    // may complete and free the IRP. Do not touch the packet again.
    run(device, irp);
    1
}
