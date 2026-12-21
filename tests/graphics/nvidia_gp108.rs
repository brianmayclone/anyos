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
