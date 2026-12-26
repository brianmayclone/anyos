//! Writing an image to a drive, the same on every system. What a drive is and
//! who may write to it is the matter of the program.

/// Blocks as large as any stick writes at once. The size also satisfies the
/// alignment that unbuffered access needs.
pub const CHUNK: usize = 4 << 20;
/// Whole sectors, also for drives with large ones
pub const SECTOR: usize = 4096;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Step {
    Writing,
    Checking,
}
pub trait Job {
    type Error;
    /// Fill the buffer from the image.
    fn image(&mut self, at: u64, b: &mut [u8]) -> Result<(), Self::Error>;
    fn write(&mut self, at: u64, b: &[u8]) -> Result<(), Self::Error>;
    fn read(&mut self, at: u64, b: &mut [u8]) -> Result<(), Self::Error>;
    /// Everything is written. From now on the drive itself has to answer, not
    /// the memory of the system.
    fn settle(&mut self) -> Result<(), Self::Error>;
    /// An error if the user cancelled
    fn check(&mut self) -> Result<(), Self::Error>;
    fn progress(&mut self, step: Step, bytes: u64);
    /// The drive returned something else.
    fn differs() -> Self::Error;
}

/// Write an image and compare what the drive returns. The first block comes
/// last, so that an interrupted stick does not look like a usable one. Both
/// buffers have `CHUNK` bytes, `ours` with zeros.
pub fn write<J: Job>(job: &mut J, bytes: u64, ours: &mut [u8], theirs: &mut [u8]) -> Result<(), J::Error> {
    let chunk = CHUNK as u64;
    let length = |block: u64| chunk.min(bytes - block * chunk) as usize;
    // Clear the start, which removes the old partition table.
    job.write(0, ours)?;
    let blocks = bytes.div_ceil(chunk);
    for (n, block) in (1..blocks).chain([0]).enumerate() {
        job.check()?;
        let have = length(block);
        let whole = have.next_multiple_of(SECTOR);
        job.image(block * chunk, &mut ours[..have])?;
        ours[have..whole].fill(0);
        job.write(block * chunk, &ours[..whole])?;
        job.progress(Step::Writing, ((n as u64 + 1) * chunk).min(bytes));
    }
    job.settle()?;
    for block in 0..blocks {
        job.check()?;
        let have = length(block);
        job.image(block * chunk, &mut ours[..have])?;
        job.read(block * chunk, &mut theirs[..have.next_multiple_of(SECTOR)])?;
        if ours[..have] != theirs[..have] {
            return Err(J::differs());
        }
        job.progress(Step::Checking, ((block + 1) * chunk).min(bytes));
    }
    Ok(())
}
