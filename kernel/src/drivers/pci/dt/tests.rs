//! Exercise the wire format, including forward phandle references. No
//! firmware pointers, PCI probing or GIC accesses are needed for these tests.
use super::parse;
use crate::kunit::TestContext;
use alloc::vec::Vec;

#[derive(Default)]
struct Blob {
    data: Vec<u8>,
    strings: Vec<u8>,
}

impl Blob {
    fn words(&mut self, values: &[u32]) {
        for v in values {
            self.data.extend_from_slice(&v.to_be_bytes());
        }
    }

    fn padded(&mut self, bytes: &[u8]) {
        self.data.extend_from_slice(bytes);
        self.data.resize(self.data.len().next_multiple_of(4), 0);
    }

    fn node(&mut self, name: &[u8]) {
        self.words(&[1]);
        self.padded(name);
    }

    fn property(&mut self, name: &str, len: usize) {
        self.words(&[3, len as u32, self.strings.len() as u32]);
        self.strings.extend_from_slice(name.as_bytes());
        self.strings.push(0);
    }

    fn cells(&mut self, name: &str, values: &[u32]) {
        self.property(name, values.len() * 4);
        self.words(values);
    }

    fn compatible(&mut self, name: &[u8]) {
        self.property("compatible", name.len());
        self.padded(name);
    }

    fn finish(mut self) -> Vec<u8> {
        self.words(&[2, 9]);
        let len = self.data.len() as u32;
        let strings = self.strings.len() as u32;
        let mut result = Self::default();
        result.words(&[0xd00d_feed, 56 + len + strings, 56, 56 + len, 40,
                       17, 16, 0, strings, len, 0, 0, 0, 0]);
        result.data.extend_from_slice(&self.data);
        result.data.extend_from_slice(&self.strings);
        result.data
    }
}

fn fixture(extra: impl FnOnce(&mut Blob)) -> Vec<u8> {
    let mut b = Blob::default();
    b.node(b"\0");
    b.cells("#address-cells", &[2]);
    b.cells("#size-cells", &[2]);
    b.cells("dma-coherent", &[]);
    b.node(b"pcie@4010000000\0");
    b.compatible(b"vendor,example\0pci-host-ecam-generic\0");
    b.cells("#address-cells", &[3]);
    b.cells("#size-cells", &[2]);
    b.cells("#interrupt-cells", &[1]);
    b.cells("reg", &[0x40, 0x1000_0000, 0, 0x0100_0000]);
    b.cells("bus-range", &[16, 31]);
    b.cells("ranges", &[
        0x0100_0000, 0, 0, 0, 0x3eff_0000, 0, 65536,
        0x0200_0000, 0, 0x8000_0000, 0, 0x1000_0000, 0, 0x2000_0000,
        0x4300_0000, 1, 0, 0x80, 0, 2, 0,
    ]);
    b.cells("interrupt-map-mask", &[0x1800, 0, 0, 7]);
    b.cells("interrupt-map", &[
        0x0800, 0, 0, 1, 71, 0, 0, 0, 4, 4,
        0x0800, 0, 0, 2, 71, 0, 0, 0, 5, 4,
    ]);
    b.cells("msi-map-mask", &[0xff]);
    b.cells("msi-map", &[8, 92, 0x1234, 8]);
    extra(&mut b);
    b.words(&[2, 4]); // END_NODE, NOP
    b.node(b"gic@8000000\0");
    b.compatible(b"arm,gic-v3\0");
    b.cells("phandle", &[71]);
    b.cells("#address-cells", &[2]);
    b.cells("#size-cells", &[2]);
    b.cells("#interrupt-cells", &[3]);
    b.cells("interrupt-controller", &[]);
    b.cells("ranges", &[]);
    b.node(b"its@8080000\0");
    b.compatible(b"arm,gic-v3-its\0");
    b.cells("phandle", &[92]);
    b.cells("msi-controller", &[]);
    b.cells("#msi-cells", &[1]);
    b.cells("reg", &[0, 0x0808_0000, 0, 0x20000]);
    b.words(&[2, 2]);
    b.finish()
}

pub(crate) fn test_ranges(ctx: &mut TestContext) {
    let blob = fixture(|_| {});
    let Some(host) = parse(&blob) else {
        ctx.expect_true(false, "generic ECAM host");
        return;
    };
    ctx.expect_eq(host.ecam, 0x40_1000_0000, "64-bit ECAM");
    ctx.expect_eq((host.first, host.last), (16, 31), "nonzero first bus");
    ctx.expect_true(host.coherent && host.dma_supported, "root DMA coherence");
    ctx.expect_eq(host.ranges.len(), 3, "three windows");
    if let [io, mem, high] = host.ranges.as_slice() {
        ctx.expect_true(io.io && io.cpu == 0x3eff_0000, "I/O aperture");
        ctx.expect_eq((mem.pci, mem.cpu), (0x8000_0000, 0x1000_0000), "translated MMIO");
        ctx.expect_true(high.wide && high.prefetch && high.size == 2 << 32, "64-bit prefetch");
    }
    let restricted = fixture(|b| b.cells("iommu-map", &[0, 42, 0, 65536]));
    ctx.expect_true(parse(&restricted).is_some_and(|h| !h.dma_supported), "IOMMU requires DMA setup");
    let disabled = fixture(|b| {
        b.property("status", 9);
        b.padded(b"disabled\0");
    });
    ctx.expect_true(parse(&disabled).is_none(), "disabled host");
    ctx.expect_true(parse(&blob[..blob.len() - 1]).is_none(), "truncated FDT");
    let mut invalid = blob;
    invalid[36..40].copy_from_slice(&u32::MAX.to_be_bytes());
    ctx.expect_true(parse(&invalid).is_none(), "structure length outside FDT");
}

pub(crate) fn test_interrupt_map(ctx: &mut TestContext) {
    let mut blob = fixture(|_| {});
    let Some(host) = parse(&blob) else {
        ctx.expect_true(false, "interrupt fixture");
        return;
    };
    ctx.expect_eq(host.irq(16, 1, 0, 1), Some(36), "SPI offset");
    ctx.expect_eq(host.irq(31, 5, 7, 2), Some(37), "masked bus, device and function");
    ctx.expect_eq(host.irq(16, 2, 0, 1), None, "unmapped device");
    ctx.expect_eq(host.irq(16, 1, 0, 9), None, "invalid pin cannot alias pin one");
    ctx.expect_eq(host.irq(15, 1, 0, 1), None, "bus below range");
    ctx.expect_eq(host.msi(0x1008), Some((0x0808_0000, 0x1234)), "ITS and device base");
    ctx.expect_eq(host.msi(0x1f0f), Some((0x0808_0000, 0x123b)), "masked last requester");
    ctx.expect_eq(host.msi(0x1010), None, "end is exclusive");
    ctx.expect_eq(host.msi(0x2008), None, "outside bus range");
    let target = 71u32.to_be_bytes();
    if let Some(i) = blob.windows(4).position(|w| w == target) {
        blob[i..i+4].copy_from_slice(&93u32.to_be_bytes());
    }
    ctx.expect_true(parse(&blob).is_none(), "unresolved GIC phandle");
}
