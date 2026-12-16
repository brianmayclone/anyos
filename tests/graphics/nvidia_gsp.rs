//! Optional format validation against original firmware. No PCI or MMIO.
extern crate alloc;
#[path = "../../drivers/gpu/nvidia/gsp.rs"]
mod gsp;
use gsp::{inspect, Error, File, PAGE};
use std::cell::Cell;

struct Source {
    bytes: Vec<u8>,
    read: Cell<usize>,
}
impl Source {
    fn open(name: &str) -> Self {
        let path = std::path::PathBuf::from(std::env::var_os("NV_FIRMWARE").unwrap())
            .join(format!("{name}-570.144.bin"));
        Self {
            bytes: std::fs::read(path).unwrap(),
            read: Cell::new(0),
        }
    }
}
impl File for Source {
    fn size(&self) -> usize {
        self.bytes.len()
    }
    fn read_at(&self, offset: usize, dst: &mut [u8]) -> Result<(), Error> {
        assert!(dst.len() <= 65536);
        let end = offset.checked_add(dst.len()).ok_or(Error::Read)?;
        dst.copy_from_slice(self.bytes.get(offset..end).ok_or(Error::Read)?);
        self.read.set(self.read.get() + dst.len());
        Ok(())
    }
}

#[test]
#[ignore = "needs local GB20x firmware files, see nvidia.md"]
fn r570_envelopes_and_dma_pages() {
    let mut fmc = Source::open("fmc");
    let mut boot = Source::open("bootloader");
    let mut rm = Source::open("gsp");
    let b = inspect(&fmc, &boot, &rm).unwrap();
    assert!(rm.read.get() < 2048);
    assert_eq!(b.fmc.image.len, 199240);
    assert_eq!(&b.fmc.hash, fmc.bytes[0x150..0x180].as_ref());
    assert_eq!(&b.fmc.signature, fmc.bytes[0x180..0x1e0].as_ref());
    assert_eq!(&b.fmc.public_key, fmc.bytes[0x1e0..0x241].as_ref());
    assert_eq!(b.boot.image.len, 200704);
    assert_eq!(b.boot.manifest.offset, 0);
    assert_eq!(b.boot.data.offset, 2560);
    assert_eq!(b.boot.code.offset, 45568);
    assert_eq!(b.signature.offset, 0x3c9906c);
    assert_eq!(b.image.len, 63541248);
    let mut staged = vec![0; b.image.len];
    b.image.copy(&rm, &mut staged).unwrap();
    assert_eq!(staged, rm.bytes[0x40..0x3c99040]);
    let data: Vec<_> = (0..b.image.len / PAGE)
        .map(|p| 0x100000000 + p as u64 * 8192)
        .collect();
    let mut addr: Vec<_> = (0..b.table_pages())
        .map(|p| 0x300000000 + p as u64 * 0x3000)
        .collect();
    assert_eq!((data.len(), addr.len()), (15513, 33));
    let mut tables = vec![[u64::MAX; 512]; addr.len()];
    let root = b.radix3(&data, &addr, &mut tables).unwrap();
    assert_eq!(root, addr[0]);
    let boot_args = gsp::ColdBoot {
        radix_root: root,
        bootloader: 0x400000000,
        rm_signature: 0x400100000,
        metadata: 0x400200000,
        libos_args: 0x400300000,
        firmware_heap_bytes: 170 << 20,
    };
    let args = b.cold_boot(boot_args).unwrap();
    assert_eq!(&args.wpr[16..24], &root.to_le_bytes());
    assert_eq!(&args.wpr[48..56], &45568u64.to_le_bytes());
    assert_eq!(&args.wpr[72..80], &boot_args.rm_signature.to_le_bytes());
    assert_eq!(&args.wpr[244..248], &0x1820000u32.to_le_bytes());
    assert_eq!(&args.wpr[248..], &[0; 8]);
    assert_eq!(&args.params[16..24], &boot_args.metadata.to_le_bytes());
    assert_eq!(&args.params[48..56], &boot_args.libos_args.to_le_bytes());
    assert_eq!(args.reserved_bytes, 28 << 20);
    assert_eq!(
        b.cold_boot(gsp::ColdBoot {
            metadata: root,
            ..boot_args
        })
        .err(),
        Some(Error::Dma)
    );
    assert_eq!(tables[0][0], addr[1]);
    assert_eq!(tables[0][1], 0);
    for (i, &dma) in data.iter().enumerate() {
        assert_eq!(tables[1][i / 512], addr[2 + i / 512]);
        assert_eq!(tables[2 + i / 512][i % 512], dma);
    }
    assert!(tables[32][15513 % 512..].iter().all(|&x| x == 0));
    assert!(tables[1][31..].iter().all(|&x| x == 0));
    assert_eq!(b.radix3(&data[1..], &addr, &mut tables), Err(Error::Dma));
    addr[2] = data[500];
    assert_eq!(b.radix3(&data, &addr, &mut tables), Err(Error::Dma));
    addr[2] += 1;
    assert_eq!(b.radix3(&data, &addr, &mut tables), Err(Error::Dma));
    rm.bytes[0x3c99064] ^= 1;
    assert_eq!(inspect(&fmc, &boot, &rm).err(), Some(Error::Version));
    rm.bytes[0x3c99064] ^= 1;
    boot.bytes[72..76].copy_from_slice(&0u32.to_le_bytes());
    assert_eq!(inspect(&fmc, &boot, &rm).err(), Some(Error::Descriptor));
    boot.bytes[72..76].copy_from_slice(&45568u32.to_le_bytes());
    fmc.bytes[0x8000] ^= 1;
    assert_eq!(inspect(&fmc, &boot, &rm).err(), Some(Error::Checksum));
    rm.bytes[40..48].copy_from_slice(&u64::MAX.to_le_bytes());
    assert_eq!(inspect(&fmc, &boot, &rm).err(), Some(Error::Range));
}
