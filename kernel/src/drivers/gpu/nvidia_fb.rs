//! NVIDIA firmware scanout. Engine support is advertised only after a
//! matching vendor driver attaches a native compute queue.
use crate::drivers::pci::PciDevice;
use alloc::boxed::Box;

#[cfg(target_arch = "x86_64")]
use super::native;

#[cfg(target_arch = "x86_64")]
#[path = "../../../../drivers/gpu/nvidia/mod.rs"]
pub(crate) mod compute;

#[cfg(target_arch = "x86_64")]
#[path = "../../../../drivers/gpu/nvidia/gsp.rs"]
pub(crate) mod gsp;

#[cfg(all(target_arch = "x86_64", not(test)))]
mod firmware_files {
    use super::gsp::{self, Error};
    use crate::fs::{file::FileFlags, vfs};

    struct File {
        fd: u32,
        size: usize,
    }

    impl Drop for File {
        fn drop(&mut self) {
            vfs::decref(self.fd);
        }
    }

    impl File {
        fn open(path: &str) -> Option<Self> {
            let fd = vfs::open(path, FileFlags::READ_ONLY).ok()?;
            let mut file = File { fd, size: 0 };
            file.size = usize::try_from(vfs::fstat(fd).ok()?.1).ok()?;
            Some(file)
        }
    }

    impl gsp::File for File {
        fn size(&self) -> usize {
            self.size
        }
        fn read_at(&self, mut offset: usize, mut dst: &mut [u8]) -> Result<(), Error> {
            if offset
                .checked_add(dst.len())
                .is_none_or(|end| end > self.size)
            {
                return Err(Error::Read);
            }
            while !dst.is_empty() {
                let n = vfs::read_at(self.fd, offset as u64, dst).map_err(|_| Error::Read)?;
                if n == 0 || n > dst.len() {
                    return Err(Error::Read);
                }
                offset += n;
                dst = &mut dst[n..];
            }
            Ok(())
        }
    }

    // Must run after the root mount. Never sleep on the VFS under the GPU lock.
    // The presence of this bundle identifies its format, not a compatible chip.
    pub(crate) fn check_firmware() {
        if super::super::with_gpu(|gpu| gpu.driver_type_name() == "nvidia") != Some(true) {
            return;
        }
        let Some(rm) = File::open("/System/Drivers/nvidia/gb202/gsp/gsp-570.144.bin") else {
            return;
        };
        let (Some(fmc), Some(boot)) = (
            File::open("/System/Drivers/nvidia/gb202/gsp/fmc-570.144.bin"),
            File::open("/System/Drivers/nvidia/gb202/gsp/bootloader-570.144.bin"),
        ) else {
            crate::serial_println!("NVIDIA: incomplete optional GB20x firmware bundle");
            return;
        };
        match gsp::inspect(&fmc, &boot, &rm) {
            Ok(bundle) => crate::serial_println!(
                "NVIDIA: GB20x 570.144 headers OK, GSP={} bytes, radix3={} pages, firmware not started",
                bundle.image.len, bundle.table_pages()
            ),
            Err(error) => crate::serial_println!("NVIDIA: rejected GB20x firmware headers ({:?})", error),
        }
    }
}

#[cfg(all(target_arch = "x86_64", not(test)))]
pub(crate) use firmware_files::check_firmware;

/// Only the GPU resource manager may hand us a live, isolated channel.
/// A firmware scanout alone cannot be used to discover any of its mappings.
#[cfg(target_arch = "x86_64")]
pub(crate) fn attach_compute(
    gpu: &mut dyn super::GpuDriver,
    channel: Box<dyn compute::ChannelLease>,
) -> bool {
    let info = gpu.compute_info();
    if gpu.driver_type_name() != "nvidia"
        || info.caps != 0
        || info.flags & libgpu_abi::INFO_PCI == 0
    {
        return false;
    }
    let adapter = native::Adapter {
        pci_id: info.pci_id,
        location: info.location,
    };
    compute::verified(adapter, channel).is_some_and(|engine| gpu.attach_compute(engine))
}

pub fn init_and_register(pci: &PciDevice) -> bool {
    pci.vendor_id == 0x10DE
        && super::firmware::register(pci, "NVIDIA firmware framebuffer", "nvidia", "NVIDIA")
}

pub fn probe(pci: &PciDevice) -> Option<Box<dyn crate::drivers::hal::Driver>> {
    if init_and_register(pci) {
        super::create_hal_driver("NVIDIA GeForce")
    } else {
        None
    }
}
