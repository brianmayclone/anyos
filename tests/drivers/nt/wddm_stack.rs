// SPDX-License-Identifier: MIT
//! Host-side attachment tests with a fixed PCI pair and writable DEVICE_OBJECTs.
extern crate alloc;

mod sync {
    pub mod spinlock {
        use std::sync::{Mutex, MutexGuard};
        pub struct Spinlock<T>(Mutex<T>);
        impl<T> Spinlock<T> {
            pub fn new(value: T) -> Self { Self(Mutex::new(value)) }
            pub fn lock(&self) -> MutexGuard<'_, T> { self.0.lock().unwrap() }
        }
    }
}

mod storport {
    pub unsafe fn set<T: Copy>(base: *mut u8, at: usize, value: T) {
        base.add(at).cast::<T>().write_unaligned(value)
    }
}

mod context {
    use crate::{sync::spinlock::Spinlock, wddm::stack::Table};
    use std::{cell::Cell, sync::atomic::AtomicBool};

    pub struct Domain {
        pub stack: Spinlock<Table>,
        pub apart: AtomicBool,
    }
    impl Domain {
        pub fn dead(&self) -> bool { false }
    }

    fn new() -> &'static Domain {
        Box::leak(Box::new(Domain {
            stack: Spinlock::new(Table::default()),
            apart: AtomicBool::new(true),
        }))
    }

    thread_local! {
        static FIRST: &'static Domain = new();
        static SECOND: &'static Domain = new();
        pub static OTHER: Cell<bool> = const { Cell::new(false) };
    }
    pub fn domain() -> Option<&'static Domain> {
        Some(if OTHER.get() { SECOND.with(|d| *d) } else { FIRST.with(|d| *d) })
    }
}

#[path = "../../../drivers/nt/wddm"]
mod wddm {
    const PDO: u64 = 0x1000;
    const TOP: u64 = 0x2000;
    mod pcilist {
        use super::{PDO, TOP};
        pub fn topmost(object: u64) -> u64 { if object == PDO { TOP } else { object } }
        pub fn lowest(object: u64) -> u64 { if object == TOP { PDO } else { object } }
        pub fn known_target(object: u64) -> bool { matches!(object, PDO | TOP) }
    }
    #[path = "stack.rs"]
    pub mod stack;

    use stack::{attach, detach, forget, lower, lowest, remember, topmost};

    fn object(bytes: &mut [u8; 0x150]) -> u64 {
        bytes[0x4c] = 1;
        bytes.as_mut_ptr() as u64
    }

    fn check(bytes: &[u8; 0x150], above: u64, depth: u8) {
        assert_eq!(u64::from_le_bytes(bytes[0x18..0x20].try_into().unwrap()), above);
        assert_eq!(bytes[0x4c], depth);
    }

    #[test]
    fn attaching_to_pdo_stacks_above_the_fixed_pair_and_detaches_the_middle() {
        let (mut a, mut b) = ([0; 0x150], [0; 0x150]);
        let (first, second) = (object(&mut a), object(&mut b));
        unsafe {
            assert!(remember(first) && remember(second));
            assert_eq!(attach(first, PDO), TOP);
            assert_eq!(attach(second, PDO), first);
            for item in [PDO, TOP, first, second] {
                assert_eq!(topmost(item), second);
                assert_eq!(lowest(item), PDO);
            }
            assert_eq!((lower(second), lower(first), lower(TOP), lower(PDO)), (first, TOP, PDO, 0));
            check(&a, second, 3);
            check(&b, 0, 4);
            detach(PDO);
            assert_eq!((lower(TOP), lower(first), topmost(PDO)), (PDO, TOP, second));
            detach(TOP);
            assert_eq!((lower(second), lowest(second), topmost(PDO)), (TOP, PDO, second));
            assert_eq!((lower(first), lowest(first), topmost(first)), (0, first, first));
            check(&a, 0, 1);
            check(&b, 0, 3);
            detach(TOP);
            assert_eq!((topmost(PDO), lowest(TOP), lower(TOP)), (TOP, PDO, PDO));
            check(&b, 0, 1);
            assert!(forget(first) && forget(second));
        }
    }

    #[test]
    fn forgetting_a_middle_device_repairs_both_neighbors() {
        let (mut a, mut b, mut c) = ([0; 0x150], [0; 0x150], [0; 0x150]);
        let (base, middle, high) = (object(&mut a), object(&mut b), object(&mut c));
        unsafe {
            assert!(remember(base) && remember(middle) && remember(high));
            assert_eq!(attach(middle, base), base);
            assert_eq!(attach(high, middle), middle);
            check(&a, middle, 1);
            check(&b, high, 2);
            check(&c, 0, 3);
            assert!(forget(middle));
            assert!(!forget(middle));
            assert_eq!((topmost(base), lower(high), lowest(high)), (high, base, base));
            check(&a, high, 1);
            check(&c, 0, 2);
            assert!(forget(high));
            check(&a, 0, 1);
            assert_eq!(topmost(base), base);
            assert!(forget(base));
        }
    }

    #[test]
    fn private_base_alignment_propagates_and_is_cleared_on_removal() {
        let (mut a, mut b, mut c) = ([0; 0x150], [0; 0x150], [0; 0x150]);
        let alignment = |bytes: &[u8; 0x150]| u32::from_le_bytes(bytes[0x98..0x9c].try_into().unwrap());
        a[0x98..0x9c].copy_from_slice(&0x1ffu32.to_le_bytes());
        let (base, middle, high) = (object(&mut a), object(&mut b), object(&mut c));
        unsafe {
            assert!(remember(base) && remember(middle) && remember(high));
            assert_eq!(attach(middle, base), base);
            assert_eq!(attach(high, base), middle);
            assert_eq!((alignment(&b), alignment(&c)), (0x1ff, 0x1ff));
            assert!(forget(base));
            assert_eq!((lower(middle), lower(high)), (0, middle));
            assert_eq!((topmost(middle), lowest(high)), (high, middle));
            check(&a, 0, 1);
            check(&b, high, 1);
            check(&c, 0, 2);
            assert_eq!((alignment(&b), alignment(&c)), (0, 0));
            assert!(forget(high) && forget(middle));
        }
    }

    #[test]
    fn duplicate_cycle_and_foreign_requests_leave_the_stack_intact() {
        let (mut a, mut b, mut c) = ([0; 0x150], [0; 0x150], [0; 0x150]);
        let (base, high, foreign) = (object(&mut a), object(&mut b), object(&mut c));
        unsafe {
            assert!(remember(base) && remember(high));
            assert!(!remember(base));
            assert_eq!(attach(base, base), 0);
            assert_eq!(attach(foreign, PDO), 0);
            assert_eq!(attach(base, foreign), 0);
            assert_eq!(attach(high, base), base);
            assert_eq!(attach(high, base), 0);
            assert_eq!(attach(high, PDO), 0);
            assert_eq!(attach(base, high), 0);
            assert_eq!((lower(high), topmost(base), topmost(PDO)), (base, high, TOP));
            check(&a, high, 1);
            check(&b, 0, 2);
            check(&c, 0, 1);
            assert!(forget(high) && forget(base));
        }
    }

    #[test]
    fn each_domain_has_its_own_extension_of_the_same_pdo() {
        use crate::context::OTHER;
        let (mut a, mut b) = ([0; 0x150], [0; 0x150]);
        let (first, second) = (object(&mut a), object(&mut b));
        unsafe {
            assert!(remember(first));
            assert_eq!(attach(first, PDO), TOP);
            OTHER.set(true);
            assert_eq!(topmost(PDO), TOP);
            assert!(!forget(first));
            assert!(remember(second));
            assert_eq!(attach(second, first), 0);
            assert_eq!(attach(second, PDO), TOP);
            assert_eq!(topmost(PDO), second);
            assert!(forget(second));
            assert_eq!(topmost(PDO), TOP);
            OTHER.set(false);
            assert_eq!((topmost(PDO), lower(first)), (first, TOP));
            check(&a, 0, 3);
            assert!(forget(first));
            assert_eq!(topmost(PDO), TOP);
        }
    }

    #[test]
    fn references_pin_a_deleted_layer_until_last_release() {
        let (mut a, mut b) = ([0; 0x150], [0; 0x150]);
        let (base, high) = (object(&mut a), object(&mut b));
        unsafe {
            assert!(remember(base) && remember(high));
            assert_eq!(attach(base, PDO), TOP);
            assert_eq!(attach(high, PDO), base);
            assert_eq!(stack::depth(high), 4);
            assert_eq!(stack::top_reference(PDO), high);
            assert_eq!(stack::reference(high), Some(2));
            assert_eq!(stack::lower_reference(high), base);
            assert_eq!(stack::base_reference(high), PDO);
            assert!(!forget(base));
            assert_eq!(stack::depth(high), 3);
            assert_eq!(attach(base, PDO), 0);
            assert_eq!(stack::release(base), Some((0, true)));
            assert_eq!(stack::release(base), None);
            assert!(!forget(high));
            assert_eq!(topmost(PDO), TOP);
            assert_eq!(stack::release(high), Some((1, false)));
            assert_eq!(stack::release(high), Some((0, true)));
            assert_eq!(stack::release(high), None);
            assert_eq!(stack::release(TOP), None);
        }
    }
}
