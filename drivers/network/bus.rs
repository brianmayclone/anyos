//! What the code of network chips needs from the machine, so tests can take
//! its place.

pub trait Bus {
    fn read8(&self, reg: u32) -> u8;
    fn read16(&self, reg: u32) -> u16;
    fn read32(&self, reg: u32) -> u32;
    fn write8(&mut self, reg: u32, value: u8);
    fn write16(&mut self, reg: u32, value: u16);
    fn write32(&mut self, reg: u32, value: u32);
    fn wait_us(&self, us: u64);

    fn change8(&mut self, reg: u32, clear: u8, set: u8) {
        let value = self.read8(reg) & !clear | set;
        self.write8(reg, value);
    }
    fn change32(&mut self, reg: u32, clear: u32, set: u32) {
        let value = self.read32(reg) & !clear | set;
        self.write32(reg, value);
    }
    /// Ask every `step` microseconds, `tries` times at most.
    fn until(&self, tries: u32, step: u64, done: impl Fn(&Self) -> bool) -> bool
    where
        Self: Sized,
    {
        (0..tries).any(|_| {
            self.wait_us(step);
            done(self)
        })
    }
}

pub type Result<T> = core::result::Result<T, &'static str>;
