//! Memory that the controller reads and writes at the same time

use core::ptr::{copy_nonoverlapping, read_volatile, write_volatile};
use core::sync::atomic::{fence, Ordering};

#[derive(Clone, Copy)]
pub struct Memory {
    at: *mut u8,
    phys: u32,
}
// The controller's lock guards it.
unsafe impl Send for Memory {}

impl Memory {
    /// # Safety
    /// `at` and `phys` are the same pages, which stay for good and are only
    /// used here. Offsets must stay inside.
    pub unsafe fn new(at: *mut u8, phys: u32) -> Self {
        Self { at, phys }
    }
    pub fn phys(&self, offset: u32) -> u32 {
        self.phys + offset
    }
    pub fn get(&self, offset: u32) -> u32 {
        unsafe { read_volatile(self.at.add(offset as usize).cast()) }
    }
    pub fn put(&self, offset: u32, value: u32) {
        unsafe { write_volatile(self.at.add(offset as usize).cast(), value) }
    }
    pub fn read(&self, offset: u32, out: &mut [u8]) {
        unsafe { copy_nonoverlapping(self.at.add(offset as usize), out.as_mut_ptr(), out.len()) }
    }
    pub fn write(&self, offset: u32, data: &[u8]) {
        unsafe { copy_nonoverlapping(data.as_ptr(), self.at.add(offset as usize), data.len()) }
    }
    pub fn fence(&self) {
        fence(Ordering::SeqCst);
    }
}
