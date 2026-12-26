//! USB sticks on anyOS. The kernel does not yet let an ordinary user write a
//! drive, so `KERNEL` offers none and the window shows no choice. Once it can
//! ask the user, only `KERNEL` changes.
use super::{disk::File, Error, Result, Stage, Stop};
use crate::stick::{self, Step, CHUNK, SECTOR};
use alloc::{boxed::Box, string::String, vec, vec::Vec};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Drive {
    /// Name for the system
    pub id: String,
    /// Maker and model
    pub name: String,
    pub bytes: u64,
}
/// Sticks that may be written
pub trait Sticks: Sync {
    /// Removable drives that do not hold the running system
    fn list(&self) -> Vec<Drive>;
    /// The system asks the user, with name and size of the drive. Fails with
    /// `Denied`, `Busy` or `Gone`. The permission ends with the result.
    fn open(&self, drive: &Drive) -> Result<Box<dyn Access>>;
}
/// Whole sectors only. `Disk` for every failure, also of a missing stick.
pub trait Access {
    fn write(&mut self, at: u64, b: &[u8]) -> Result<()>;
    fn read(&mut self, at: u64, b: &mut [u8]) -> Result<()>;
    /// Wait until the drive has everything, and empty the caches on the way.
    fn settle(&mut self) -> Result<()>;
}

struct None;
impl Sticks for None {
    fn list(&self) -> Vec<Drive> {
        Vec::new()
    }
    fn open(&self, _: &Drive) -> Result<Box<dyn Access>> {
        Err(Error::Denied)
    }
}
pub static KERNEL: &dyn Sticks = &None;

struct Job<'a> {
    image: File,
    drive: Box<dyn Access>,
    stop: &'a Stop,
    tell: &'a dyn Fn(Stage, f32),
    bytes: u64,
}
impl stick::Job for Job<'_> {
    type Error = Error;
    fn image(&mut self, at: u64, b: &mut [u8]) -> Result<()> {
        self.image.read_at(at, b)
    }
    fn write(&mut self, at: u64, b: &[u8]) -> Result<()> {
        self.drive.write(at, b)
    }
    fn read(&mut self, at: u64, b: &mut [u8]) -> Result<()> {
        self.drive.read(at, b)
    }
    fn settle(&mut self) -> Result<()> {
        self.drive.settle()
    }
    fn check(&mut self) -> Result<()> {
        self.stop.check()
    }
    fn progress(&mut self, step: Step, bytes: u64) {
        let stage = if step == Step::Writing { Stage::Writing } else { Stage::Checking };
        (self.tell)(stage, bytes as f32 / self.bytes as f32);
    }
    fn differs() -> Error {
        Error::Defective
    }
}
pub fn fits(bytes: u64, drive: &Drive) -> Result<()> {
    if bytes.next_multiple_of(SECTOR as u64) > drive.bytes { Err(Error::Small(bytes)) } else { Ok(()) }
}
/// Write the image to the drive and compare.
pub fn put(sticks: &dyn Sticks, drive: &Drive, image: &str, stop: &Stop, tell: &dyn Fn(Stage, f32)) -> Result<()> {
    let bytes = super::disk::size(image);
    if bytes == 0 {
        return Err(Error::Disk);
    }
    fits(bytes, drive)?;
    let here = || sticks.list().contains(drive);
    if !here() {
        return Err(Error::Gone);
    }
    let image = File::open(image)?;
    let (mut ours, mut theirs) = (vec![0; CHUNK], vec![0; CHUNK]);
    let end = sticks
        .open(drive)
        .and_then(|open| stick::write(&mut Job { image, drive: open, stop, tell, bytes }, bytes, &mut ours, &mut theirs));
    if end == Err(Error::Disk) {
        // The system needs a moment to notice that a stick was pulled out.
        for _ in 0..10 {
            if !here() {
                return Err(Error::Gone);
            }
            anyos_std::process::sleep(200);
        }
    }
    end
}
