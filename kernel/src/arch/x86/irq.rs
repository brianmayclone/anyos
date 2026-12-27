/// Dynamic IRQ handler registration.
/// Uses AtomicPtr for lock-free access from interrupt context.
/// Several PCI devices can share a line. All handlers of a line are called,
/// and each asks its own device whether it has something to do.
use core::sync::atomic::{AtomicPtr, Ordering};

/// IRQ handler function type. Takes the IRQ number as parameter.
pub type IrqHandler = fn(irq: u8);

const MAX_IRQS: usize = 32;
/// Old chipsets put every PCI device on two or three lines. The handlers of a
/// line fill one cache line.
const SHARED: usize = 8;

/// Handlers per IRQ line. Null means a free place.
/// IRQ 0-15: legacy PIC / I/O APIC (INT 32-47)
/// IRQ 16+:  LAPIC vectors (INT 48+): 16=LAPIC timer, etc.
#[repr(align(64))]
struct Line([AtomicPtr<()>; SHARED]);
static LINES: [Line; MAX_IRQS] =
    [const { Line([const { AtomicPtr::new(core::ptr::null_mut()) }; SHARED]) }; MAX_IRQS];

/// Add a handler to a line. Those of other devices stay. Returns false if the
/// line has no free place.
pub fn register_irq(irq: u8, handler: IrqHandler) -> bool {
    let Some(line) = LINES.get(irq as usize) else { return false };
    let added = line.0.iter().any(|place| {
        place
            .compare_exchange(core::ptr::null_mut(), handler as *mut (), Ordering::SeqCst, Ordering::SeqCst)
            .is_ok()
    });
    if !added {
        crate::serial_println!("[irq] WARNING: IRQ {} has {} handlers, no room for more", irq, SHARED);
    }
    added
}

/// Release every handler of a line.
pub fn unregister_irq(irq: u8) {
    for place in LINES.get(irq as usize).iter().flat_map(|line| &line.0) {
        place.store(core::ptr::null_mut(), Ordering::SeqCst);
    }
}

/// Release only the specified handler, preserving any other shared user.
pub fn unregister_handler(irq: u8, handler: IrqHandler) {
    let Some(line) = LINES.get(irq as usize) else { return };
    line.0.iter().any(|place| {
        place
            .compare_exchange(handler as *mut (), core::ptr::null_mut(), Ordering::SeqCst, Ordering::SeqCst)
            .is_ok()
    });
}

/// Dispatch an IRQ to its registered handler(s).
/// Returns true if at least one handler was found and called.
pub fn dispatch_irq(irq: u8) -> bool {
    let mut handled = false;
    for place in LINES.get(irq as usize).iter().flat_map(|line| &line.0) {
        let handler = place.load(Ordering::Acquire);
        if !handler.is_null() {
            let handler: IrqHandler = unsafe { core::mem::transmute(handler) };
            handler(irq);
            handled = true;
        }
    }
    handled
}
