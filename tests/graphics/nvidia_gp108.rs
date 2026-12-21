//! CPU-only tests. Optional local firmware from the private staging script.
extern crate alloc;
#[path = "../../kernel/src/crypto/sha256.rs"]
pub mod sha256;
mod crypto {
    pub use crate::sha256;
}
#[path = "../../drivers/gpu/nvidia/gp108.rs"]
mod gp108;
use gp108::{Error, Plan};
const P520: u32 = 0x1d34_10de;
#[test]
fn reject_unknown_pci_before_loading() {
    for id in [0x2b8510de, 0x1d341002, 0x1d3310de] {
        assert!(matches!(
            Plan::prepare(id, |_, _| panic!()),
            Err(Error::Device)
        ))
    }
}
#[test]
fn absent_or_unpinned_firmware_is_not_accepted() {
    assert!(matches!(
        Plan::prepare(P520, |_, _| Err(Error::Missing)),
        Err(Error::Missing)
    ));
    for extra in [0, 1] {
        assert!(matches!(
            Plan::prepare(P520, |_, n| Ok(vec![0; n + extra])),
            Err(Error::Mismatch)
        ))
    }
}
#[test]
#[ignore = "set ANYOS_GP108 to private nvidia/gp108 directory"]
fn complete_pascal_plan() {
    let root = std::path::PathBuf::from(std::env::var("ANYOS_GP108").unwrap());
    let mut names = Vec::new();
    let plan = Plan::prepare(P520, |p, n| {
        names.push(p.to_string());
        let bytes = std::fs::read(root.join(p)).unwrap();
        assert_eq!(n, bytes.len());
        Ok(bytes)
    })
    .unwrap();
    assert_eq!(names.len(), 19);
    for (falcon, name, id, imem) in [
        (&plan.fecs, "fecs", 2, 0x5c00),
        (&plan.gpccs, "gpccs", 3, 0x3400),
    ] {
        let file = |part: &str| std::fs::read(root.join(format!("gr/{name}_{part}.bin"))).unwrap();
        assert_eq!(falcon.imem_offset, imem);
        assert_eq!(falcon.signature[72], id);
        assert_eq!(falcon.code_start, 256);
        assert_eq!(&falcon.image[..256], &file("bl")[64..320]);
        let inst = file("inst");
        let data = file("data");
        assert_eq!(falcon.data_start, 256 + inst.len().next_multiple_of(256));
        let code_end = 256 + inst.len();
        assert_eq!(&falcon.image[256..code_end], inst);
        assert!(falcon.image[code_end..falcon.data_start]
            .iter()
            .all(|&b| b == 0));
        let data_end = falcon.data_start + data.len();
        assert_eq!(&falcon.image[falcon.data_start..data_end], data);
        assert!(falcon.image[data_end..].iter().all(|&b| b == 0));
    }
    assert_eq!(plan.methods().count(), 1536);
    for class in [0xc197, 0xc1c0, 0x902d] {
        assert!(plan.methods().any(|(c, _, _)| c == class));
    }
    for bad in names {
        assert!(matches!(
            Plan::prepare(P520, |p, _| {
                let mut bytes = std::fs::read(root.join(p)).unwrap();
                if p == bad {
                    bytes[0] ^= 1
                }
                Ok(bytes)
            }),
            Err(Error::Mismatch)
        ));
    }
}

mod ce {
    use super::{gp108::copy::*, P520};
    use std::{
        cell::{Cell, UnsafeCell},
        ptr::{read_volatile, write_volatile},
        rc::Rc,
    };

    #[repr(align(4096))]
    struct Pages(UnsafeCell<[u32; 6144]>);
    #[derive(Copy, Clone, PartialEq, Debug)]
    enum Case {
        Good,
        Stall,
        Stale,
        Partial,
        Fault,
        GetStuck,
    }
    struct Model {
        pages: Box<Pages>,
        mode: Case,
        count: Rc<Cell<usize>>,
        lost: Rc<Cell<bool>>,
        clock: Cell<u64>,
    }
    const VA: u64 = 0x1_ffff_c000;
    fn new(mode: Case) -> (Model, Rc<Cell<usize>>, Rc<Cell<bool>>) {
        let count = Rc::new(Cell::new(0));
        let lost = Rc::new(Cell::new(false));
        (
            Model {
                pages: Box::new(Pages(UnsafeCell::new([0; 6144]))),
                mode,
                count: count.clone(),
                lost: lost.clone(),
                clock: Cell::new(0),
            },
            count,
            lost,
        )
    }

    // SAFETY: the model exclusively owns six aligned, private pages. It
    // decodes each submitted packet with no device or MMIO access.
    unsafe impl Owner for Model {
        fn mapping(&self) -> Mapping {
            let cpu = self.pages.0.get() as usize;
            Mapping {
                pci: P520,
                location: 1,
                fifo: 0xc06f,
                class: 0xc1b5,
                userd: cpu + 20480,
                cpu,
                va: VA,
                bytes: 20480,
                pitch: 64,
                rows: 64,
            }
        }
        fn micros(&self) -> u64 {
            self.clock.set(self.clock.get() + 5000);
            self.clock.get()
        }
        fn quarantine(&mut self) {
            assert!(!self.lost.replace(true))
        }
        fn faulted(&self) -> bool {
            assert!(!self.lost.get());
            let m = self.mapping();
            let read = |offset: usize| {
                assert!(offset + 4 <= 24576);
                unsafe { read_volatile((m.cpu + offset) as *const u32) }
            };
            let write = |offset: usize, v| {
                assert!(offset + 4 <= 24576);
                unsafe { write_volatile((m.cpu + offset) as *mut u32, v) }
            };
            let get = read(20480 + 136);
            let put = read(20480 + 140);
            if get == put || self.mode == Case::Stall {
                return false;
            }
            if self.mode == Case::GetStuck && self.count.get() != 0 {
                return false;
            }
            self.count.set(self.count.get() + 1);
            let offset = get as usize * 8;
            let fifo = u64::from(read(offset)) | u64::from(read(offset + 4)) << 32;
            assert_eq!(fifo & (1 << 40) - 1, VA + 4096);
            assert_eq!(fifo >> 40, 21 << 2);
            let d = |i: usize| read(4096 + 4 * i);
            assert_eq!(d(0), 0x20010000);
            assert_eq!(d(1), 0xc1b5);
            assert_eq!(d(2), 0x20030090);
            assert_eq!(d(6), 0x20080100);
            assert_eq!(d(15), 0x200301c0);
            assert_eq!(d(19), 0x200100c0);
            let address = |i| ((u64::from(d(i)) << 32 | u64::from(d(i + 1))) - VA) as usize;
            assert_eq!(address(3), 8192);
            assert_eq!(d(5), self.count.get() as u32);
            assert_eq!(read(8192), !d(5));
            if self.mode == Case::Fault {
                return true;
            }
            assert!(matches!(d(20), 0x38e | 0x78e));
            let fill = d(20) & 1024 != 0;
            if fill {
                assert_eq!(d(18), 0x30004)
            }
            let width = if fill { d(13) } else { d(13) / 4 };
            let height = d(14);
            for y in 0..height {
                for x in 0..width {
                    if self.mode == Case::Partial && x == width - 1 {
                        continue;
                    }
                    let input = address(7) + (y * d(11) + x * 4) as usize;
                    let output = address(9) + (y * d(12) + x * 4) as usize;
                    assert!((12288..16384).contains(&input));
                    assert!((16384..20480).contains(&output));
                    write(output, if fill { d(16) } else { read(input) });
                }
            }
            if self.mode != Case::GetStuck {
                write(20480 + 136, put)
            }
            write(8192, d(5) - u32::from(self.mode == Case::Stale));
            false
        }
    }

    #[test]
    fn verify_private_planes_and_wrap_ring() {
        let (owner, count, lost) = new(Case::Good);
        let mut engine = Engine::verify(owner, 1).unwrap();
        assert_eq!(count.get(), 2);
        let edge = Rect {
            x: 15,
            y: 63,
            width: 1,
            height: 1,
        };
        for r in [
            Rect { x: 16, ..edge },
            Rect {
                height: u32::MAX,
                ..edge
            },
            Rect { width: 0, ..edge },
        ] {
            assert!(!engine.transfer(r, None));
        }
        assert_eq!(count.get(), 2);
        for i in 0..513 {
            assert!(engine.transfer(edge, Some(i)))
        }
        assert_eq!(count.get(), 515);
        assert!(!lost.get());
    }
    #[test]
    fn incomplete_or_wrong_output_never_yields_an_engine() {
        for case in [
            Case::Stale,
            Case::Stall,
            Case::Partial,
            Case::Fault,
            Case::GetStuck,
        ] {
            let (owner, _, lost) = new(case);
            assert!(Engine::verify(owner, 1).is_none());
            assert!(lost.get(), "{case:?}");
        }
    }
    #[test]
    fn reject_other_gpu_alias_and_bad_pitch() {
        let (owner, count, lost) = new(Case::Good);
        let m = owner.mapping();
        for bad in [
            Mapping {
                pci: 0x2b8510de,
                ..m
            },
            Mapping { fifo: 0xc96f, ..m },
            Mapping { class: 0xcec0, ..m },
            Mapping { va: 1 << 40, ..m },
            Mapping { pitch: 63, ..m },
            Mapping { userd: m.cpu, ..m },
        ] {
            assert_eq!(bad.plane(), None);
        }
        assert!(Engine::verify(owner, 2).is_none());
        assert_eq!(count.get(), 0);
        assert!(!lost.get());
    }
}
