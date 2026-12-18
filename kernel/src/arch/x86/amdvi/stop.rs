//! Coordinated handoff from controller owners to a PCI DMA domain.
//! A firmware flush or a cleared bus master bit never substitutes for the
//! device-specific stop. Errors leave the group reserved and DMA disabled
//! wherever the stop has already succeeded.
use crate::boot_info::pci::Function;
type Result<T> = core::result::Result<T, &'static str>;

/// All callbacks run with controller ownership and hotplug exclusion.
/// A device owner must stop submissions and drain its engines in `stop`.
/// `quiet` rechecks the engine state without changing the device.
pub trait Owner {
    fn identity(&self) -> Function;
    fn read(&self, offset: u8) -> Option<u32>;
    fn stop(&mut self) -> Result<()>;
    fn quiet(&self) -> bool;
    /// Write only PCI Command. The upper PCI Status half is W1C.
    fn command(&mut self, value: u16);
}

fn current(owner: &impl Owner, expected: Function) -> Result<Function> {
    let now = Function::sample(expected.bdf, false, |off| owner.read(off))?;
    if now.id != expected.id
        || now.class_rev != expected.class_rev
        || now.header != expected.header
        || now.header & 127 != 0
    {
        return Err("unconfirmed PCI endpoint");
    }
    Ok(now)
}

/// The mutable borrow holds the controller owners through handoff. This
/// only certifies this group. Other requesters and firmware are separate.
#[must_use]
pub struct Stopped<'a, T>(&'a mut [T]);

impl<T: Owner> Stopped<'_, T> {
    pub fn verify(&self) -> Result<()> {
        for owner in self.0.iter() {
            if current(owner, owner.identity())?.armed() || !owner.quiet() {
                return Err("DMA requester rearmed");
            }
        }
        Ok(())
    }
}

/// # Safety
/// Caller owns all members exclusively and provides the complete, ordered
/// group with immutable identities. Keep all DMA pins on any error. Never
/// call on a device with firmware/SMM ownership or an active host driver.
pub unsafe fn group<T: Owner>(
    owners: &mut [T],
    mut expired: impl FnMut() -> bool,
) -> Result<Stopped<'_, T>> {
    if owners.is_empty() || owners.len() > 8 {
        return Err("invalid PCI function group");
    }
    let base = owners[0].identity().bdf & !7;
    let mut last = None;
    // Refuse a stale, duplicated or foreign sibling before stopping anyone.
    for owner in owners.iter() {
        let f = owner.identity();
        if f.bdf & !7 != base || last.is_some_and(|b| b >= f.bdf) {
            return Err("inconsistent PCI function group");
        }
        current(owner, f)?;
        last = Some(f.bdf);
    }
    for owner in owners.iter_mut() {
        current(owner, owner.identity())?;
        owner.stop()?;
    }
    if owners.iter().any(|o| !o.quiet()) {
        return Err("engine still active");
    }
    for owner in owners.iter_mut() {
        current(owner, owner.identity())?;
        let command = owner
            .read(4)
            .filter(|v| *v != u32::MAX)
            .ok_or("PCI command lost")? as u16;
        if command & 4 != 0 {
            owner.command(command & !4);
        }
        if owner.read(4).map(|v| v as u16) != Some(command & !4) {
            return Err("PCI command readback failed");
        }
    }
    // A non-posted request may still be in flight after bus mastering stops.
    loop {
        let mut pending = false;
        for owner in owners.iter() {
            let f = current(owner, owner.identity())?;
            if !owner.quiet() || owner.read(4).is_none_or(|v| v & 4 != 0) {
                return Err("engine resumed during handoff");
            }
            pending |= f.armed();
        }
        if !pending {
            break;
        }
        if expired() {
            return Err("PCIe transactions pending");
        }
        core::hint::spin_loop();
    }
    let result = Stopped(owners);
    result.verify()?;
    Ok(result)
}
