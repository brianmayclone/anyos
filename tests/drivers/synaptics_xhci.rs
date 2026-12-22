// SPDX-License-Identifier: MIT
//! Exercise the real Synaptics TD state machine and Receive matcher with
//! a deterministic controller. No hardware and no user data are accessed.
#[path = "../../drivers/usb"]
mod drivers {
    #[path = "."]
    mod usb {
        #[allow(dead_code)]
        #[path = "synaptics.rs"]
        mod synaptics;
        use synaptics::{Firmware, Query};
        #[path = "xhci/poll.rs"]
        mod poll;
        #[path = "xhci/synaptics_probe.rs"]
        mod probe;
        use poll::Receive;
        use std::sync::{
            atomic::{fence, AtomicU32, Ordering},
            Mutex, MutexGuard,
        };

        #[allow(dead_code)]
        mod descriptors {
            #[derive(PartialEq)]
            pub enum UsbSpeed {
                Full,
            }
            pub struct UsbEndpoint {
                pub address: u8,
                pub attributes: u8,
                pub max_packet_size: u16,
                pub interval: u8,
            }
            pub struct UsbInterface {
                pub number: u8,
                pub alternate: u8,
                pub class: u8,
                pub subclass: u8,
                pub protocol: u8,
                pub endpoints: Vec<UsbEndpoint>,
            }
            pub struct UsbDevice {
                pub vendor_id: u16,
                pub product_id: u16,
                pub speed: UsbSpeed,
                pub interfaces: Vec<UsbInterface>,
            }
        }
        use descriptors::*;
        const TRB_NORMAL: u32 = 1;
        const TRB_IOC: u32 = 1 << 5;
        const TRB_ISP: u32 = 1 << 2;
        struct Page(u64, std::cell::UnsafeCell<[u8; 64]>);
        impl Page {
            fn new() -> Result<Self, ()> {
                Ok(Self(0x1000, std::cell::UnsafeCell::new([0; 64])))
            }
            fn ptr(&self) -> *mut u8 {
                self.1.get().cast()
            }
        }
        struct Trb {
            param: u64,
            status: u32,
            ctrl: u32,
        }
        #[derive(Default)]
        struct Ring {
            receive: Receive,
            rx_page: Option<Page>,
            playback: Option<()>,
            capture: Option<()>,
            stream_contexts: Option<()>,
        }
        impl Ring {
            fn submit(&mut self, td: &[Trb]) -> u64 {
                assert_eq!(td.len(), 1);
                let page = self.rx_page.as_ref().unwrap();
                assert_eq!(page.0, td[0].param);
                match td[0].status {
                    1 => {
                        assert_eq!(unsafe { page.ptr().read() }, 1);
                        assert_eq!(td[0].ctrl, 1 << 10 | TRB_IOC);
                    }
                    40 => assert_eq!(td[0].ctrl, 1 << 10 | TRB_IOC | TRB_ISP),
                    _ => panic!(),
                }
                32
            }
        }
        struct Slot {
            attachment: u64,
            id: u8,
            endpoints: [Option<Ring>; 4],
        }
        struct XhciController {
            slots: Vec<Slot>,
            halted: bool,
            submitted: Vec<u32>,
            stopped: Vec<usize>,
        }
        impl XhciController {
            fn slot(&self, addr: u8) -> Result<usize, ()> {
                if addr == 5 {
                    Ok(0)
                } else {
                    Err(())
                }
            }
            fn owner(&self, _: u8) -> Option<&Self> {
                Some(self)
            }
            fn owner_mut(&mut self, _: u8) -> Option<&mut Self> {
                Some(self)
            }
            fn doorbell(&mut self, id: u8, dci: u32) {
                assert_eq!(id, 12);
                self.submitted.push(dci);
            }
            fn next_event(&self) -> Option<()> {
                None
            }
            fn endpoint_command(&mut self, op: u32, id: u8, dci: usize, _: u64) -> Result<u8, ()> {
                assert_eq!((op, id), (15, 12));
                self.stopped.push(dci);
                Err(())
            }
            fn ring(&mut self, i: usize) -> &mut Ring {
                self.slots[0].endpoints[i].as_mut().unwrap()
            }
        }
        struct Lock(Mutex<XhciController>);
        impl Lock {
            fn lock(&self) -> MutexGuard<'_, XhciController> {
                self.0.lock().unwrap()
            }
        }
        static XHCI_CTRL: Lock = Lock(Mutex::new(XhciController {
            slots: Vec::new(),
            halted: false,
            submitted: Vec::new(),
            stopped: Vec::new(),
        }));
        static TICKS: AtomicU32 = AtomicU32::new(0);
        fn get_ticks() -> u32 {
            TICKS.load(Ordering::Relaxed)
        }

        #[test]
        fn version_uses_ep1_only_and_never_reuses_timed_out_dma() {
            let slot = |attachment| Slot {
                attachment,
                id: 12,
                endpoints: [None, None, Some(Ring::default()), Some(Ring::default())],
            };
            XHCI_CTRL.lock().slots.push(slot(77));
            let mut query = Query::new(probe::attachment(5).unwrap());
            assert_eq!(probe::advance(5, &mut query), Ok(None));
            assert_eq!(probe::advance(5, &mut query), Ok(None));
            assert_eq!(XHCI_CTRL.lock().submitted, [2]);
            XHCI_CTRL.lock().ring(2).receive.complete(32, 0, true);
            assert_eq!(probe::advance(5, &mut query), Ok(None));
            {
                let mut ctrl = XHCI_CTRL.lock();
                assert_eq!(ctrl.submitted, [2, 3]);
                let ep = ctrl.ring(3);
                let reply = ep.rx_page.as_mut().unwrap().1.get_mut();
                reply[10] = 10;
                reply[11] = 2;
                ep.receive.complete(32, 12, true);
            }
            assert_eq!(
                probe::advance(5, &mut query),
                Ok(Some(Firmware {
                    major: 10,
                    minor: 2,
                    build: 0
                }))
            );
            assert_eq!(XHCI_CTRL.lock().submitted, [2, 3]);
            XHCI_CTRL.lock().slots[0] = slot(78);
            assert_eq!(probe::advance(5, &mut query), Err(()));
            let mut next = Query::new(78);
            assert_eq!(probe::advance(5, &mut next), Ok(None));
            TICKS.store(1000, Ordering::Relaxed);
            assert_eq!(probe::advance(5, &mut next), Err(()));
            let mut ctrl = XHCI_CTRL.lock();
            assert_eq!(ctrl.stopped, [2]);
            assert_eq!(ctrl.submitted, [2, 3, 2]);
            assert!(ctrl.ring(2).rx_page.is_some());
            ctrl.ring(2).receive.complete(32, 0, true);
            assert_eq!(ctrl.ring(2).receive, Receive::Failed);
            drop(ctrl);

            // The xHCI event loop may already have retired the transfer
            // while the sensor worker was off CPU for more than a second.
            for dci in [2, 3] {
                let attachment = 80 + dci as u64;
                XHCI_CTRL.lock().slots[0] = slot(attachment);
                let mut q = Query::new(attachment);
                TICKS.store(u32::MAX - 99, Ordering::Relaxed);
                assert_eq!(probe::advance(5, &mut q), Ok(None));
                XHCI_CTRL.lock().ring(2).receive.complete(32, 0, true);
                if dci == 3 {
                    assert_eq!(probe::advance(5, &mut q), Ok(None));
                    let mut ctrl = XHCI_CTRL.lock();
                    let ep = ctrl.ring(3);
                    ep.rx_page.as_mut().unwrap().1.get_mut()[10] = 10;
                    ep.receive.complete(32, 12, true);
                }
                let submissions = XHCI_CTRL.lock().submitted.len();
                TICKS.store(900, Ordering::Relaxed);
                assert_eq!(probe::advance(5, &mut q), Err(()));
                let mut ctrl = XHCI_CTRL.lock();
                assert_eq!(ctrl.submitted.len(), submissions);
                assert_eq!(ctrl.stopped, [2]);
                assert_eq!(ctrl.ring(dci).receive, Receive::Idle);
                assert!(ctrl.ring(dci).rx_page.is_none());
            }
        }
    }
}
