//! Keep whole-bitmap rewrites from filling the journal with unchanged blocks.
use alloc::vec::Vec;
use corefs_core::error::{CoreFsError, CoreFsResult};
use corefs_core::storage::block_device::{check_bounds, BlockDevice, DeviceGeometry};
use corefs_core::storage::ondisk::journal_capture::JournalCapture;
use corefs_core::storage::ondisk::layout::BLOCK_SIZE;

#[derive(Debug)]
pub(super) struct MetadataJournal<'a>(JournalCapture<'a>);

impl<'a> MetadataJournal<'a> {
    pub(super) fn new(device: &'a mut dyn BlockDevice) -> Self {
        Self(JournalCapture::new(device))
    }

    pub(super) fn commit(self) -> CoreFsResult<usize> {
        self.0.commit_journaled()
    }
}

impl BlockDevice for MetadataJournal<'_> {
    fn geometry(&self) -> &DeviceGeometry {
        self.0.geometry()
    }

    fn read_at(&self, offset: u64, length: u64) -> CoreFsResult<Vec<u8>> {
        self.0.read_at(offset, length)
    }

    fn write_at(&mut self, offset: u64, data: &[u8]) -> CoreFsResult<()> {
        let block = BLOCK_SIZE as usize;
        if data.len() <= block || data.len() % block != 0 || offset % BLOCK_SIZE != 0 {
            return self.0.write_at(offset, data);
        }
        check_bounds(offset, data.len() as u64, self.capacity())?;
        // CoreFS submits complete allocation bitmaps even for a one-block
        // edit. Compare against the transaction view, which also includes
        // earlier writes, and keep every changed block in the same commit.
        let mut pos = offset;
        for window in data.chunks(64 * 1024) {
            let current = self.0.read_at(pos, window.len() as u64)?;
            if current.len() != window.len() {
                return Err(CoreFsError::State("Short metadata read during journal capture".into()));
            }
            for (old, new) in current.chunks_exact(block).zip(window.chunks_exact(block)) {
                if old != new {
                    self.0.write_at(pos, new)?;
                }
                pos += BLOCK_SIZE;
            }
        }
        Ok(())
    }

    fn sync(&mut self) -> CoreFsResult<()> {
        self.0.sync()
    }

    fn trim(&mut self, offset: u64, length: u64) -> CoreFsResult<()> {
        self.0.trim(offset, length)
    }

    fn supports_trim(&self) -> bool {
        self.0.supports_trim()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use corefs_core::storage::block_device::MemoryDevice;
    use corefs_core::storage::ondisk::volume::{format_device, FormatOptions};

    #[test]
    fn bulk_rewrite_respects_prior_writes_and_fits_the_journal() {
        let mut device = MemoryDevice::new(8 * 1024 * 1024, 512).unwrap();
        let report = format_device(&mut device, &FormatOptions::default()).unwrap();
        let start = (report.geometry.data_start + 8) * BLOCK_SIZE;
        let mut batch = alloc::vec![0; 128 * BLOCK_SIZE as usize];
        let mut journal = MetadataJournal::new(&mut device);
        journal.write_at(start, &[1; BLOCK_SIZE as usize]).unwrap();
        // Restore the first block and modify a block in the final window.
        // Reading directly from the base device would miss the restoration.
        *batch.last_mut().unwrap() = 42;
        journal.write_at(start, &batch).unwrap();
        assert_eq!(journal.commit().unwrap(), 2);
        assert_eq!(device.read_at(start, batch.len() as u64).unwrap(), batch);
    }
}
