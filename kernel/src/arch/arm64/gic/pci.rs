//! PCI interrupt routes. Keep IRQ dispatch independent of ITS command waits.
use super::{enable_irq, gicd_read, gicd_write, gicr_read, is_initialized, GICD_BASE,
            GICD_ICFGR, GICD_ISENABLER, GICD_TYPER};
use crate::sync::spinlock::Spinlock;

pub(super) const LPI_BASE: u32 = 8192;
pub(super) const LPI_COUNT: usize = 256;

#[derive(Clone, Copy)]
struct Route {
    handler: fn(u8),
    vector: u8,
}

#[derive(Clone, Copy)]
struct Line {
    intid: u32,
    routes: [Option<Route>; 8],
}

static LPI: Spinlock<[Option<Route>; LPI_COUNT]> = Spinlock::new([None; LPI_COUNT]);
static INTX: Spinlock<[Line; 32]> = Spinlock::new([Line { intid: 0, routes: [None; 8] }; 32]);

pub(super) fn publish(index: usize, handler: fn(u8), vector: u8) {
    LPI.lock()[index] = Some(Route { handler, vector });
}

/// Register a shared level-sensitive PCI SPI. The caller supplies the GIC
/// INTID (SPI number + 32). Each callback must clear its own device cause.
pub fn register_intx(intid: u32, handler: fn(u8), vector: u8) -> bool {
    if !is_initialized() || !(32..1020).contains(&intid) {
        return false;
    }
    let mut lines = INTX.lock();
    let Some(line) = lines.iter_mut().find(|line| line.intid == intid || line.intid == 0) else {
        return false;
    };
    if line.intid == 0 {
        unsafe {
            let count = ((gicd_read(GICD_TYPER) & 31) + 1) * 32;
            // Do not repurpose a live non-PCI SPI.
            if intid >= count || gicd_read(GICD_ISENABLER + intid as usize / 32 * 4)
                & (1 << (intid % 32)) != 0 {
                return false;
            }
            let cfg = GICD_ICFGR + (intid as usize / 16) * 4;
            gicd_write(cfg, gicd_read(cfg) & !(3 << (2 * (intid % 16))));
            let aff = gicr_read(0, 0x0c) as u64;
            let target = (aff & 0x00ff_ffff) | ((aff & 0xff00_0000) << 8);
            crate::arch::hal::device::write_register((GICD_BASE + 0x6000 + intid as usize * 8) as *mut u64, target);
        }
        line.intid = intid;
        line.routes[0] = Some(Route { handler, vector });
        unsafe { core::arch::asm!("dsb sy", options(nostack)); }
        enable_irq(intid);
        return true;
    }
    if line.routes.iter().flatten().any(|r| r.vector == vector &&
        core::ptr::fn_addr_eq(r.handler, handler)) {
        return true;
    }
    let Some(slot) = line.routes.iter_mut().find(|r| r.is_none()) else {
        return false;
    };
    *slot = Some(Route { handler, vector });
    true
}

pub(crate) fn dispatch_pci(intid: u32) -> bool {
    if intid >= LPI_BASE {
        let route = LPI.lock().get((intid - LPI_BASE) as usize).copied().flatten();
        if let Some(route) = route {
            (route.handler)(route.vector);
            return true;
        }
    } else {
        let routes = INTX.lock().iter().find(|l| l.intid == intid).map(|l| l.routes);
        if let Some(routes) = routes {
            for route in routes.iter().flatten() {
                (route.handler)(route.vector);
            }
            return true;
        }
    }
    false
}
