//! Where the adapters are kept, and which of them is the preferred one.
//!
//! Every adapter has a place with a lock of its own, so a slow one only holds
//! up those who use it. Nobody keeps a reference: a program can be ended at any
//! time, and nothing would give that back. An adapter that is taken out is
//! gone for everybody who comes to its place later.
//!
//! Order of the locks: `ROLES`, then the driver of one place at a time, then
//! `seen`. No register of an adapter is read under `ROLES`.
use super::NetworkDriver;
use crate::sync::spinlock::Spinlock;
use alloc::{boxed::Box, string::String, vec::Vec};
use core::sync::atomic::{AtomicU64, Ordering};

/// The place of the radio, all others are for cables.
pub const RADIO: usize = 0;
pub const PLACES: usize = 17;
type Driver = Box<dyn NetworkDriver>;

/// What is known without asking the adapter. Always of one and the same.
#[derive(Clone)]
pub struct Seen {
    pub mac: [u8; 6],
    pub link: bool,
    pub enabled: bool,
    /// Of the driver, for its own calls, and for display
    pub name: String,
    pub shown: String,
    /// On the PCI bus, if the driver tells
    pub place: Option<(u8, u8, u8)>,
    /// Another number for each adapter that was ever put into a place
    instance: u64,
}
impl Seen {
    fn of(d: &dyn NetworkDriver, enabled: bool) -> Self {
        let (name, shown) = (String::from(d.name()), String::from(d.driver_name()));
        Self { mac: d.get_mac(), link: d.link_up(), enabled, name, shown, place: d.place(), instance: 0 }
    }
}

struct Place {
    driver: Spinlock<Option<Driver>>,
    seen: Spinlock<Option<Seen>>,
}
struct Roles {
    /// The cable that is preferred if no radio is
    cable: Option<usize>,
    radio: bool,
    instances: u64,
}

pub struct Places {
    all: [Place; PLACES],
    roles: Spinlock<Roles>,
    /// Instance and place, as one value. 0 without an adapter.
    preferred: AtomicU64,
    /// Whether an adapter is switched on, also if its driver cannot do that
    on: fn(&dyn NetworkDriver) -> bool,
}

/// What a change led to
pub struct Changed {
    /// The adapter that is the preferred one now, if that may have changed
    pub preferred: Option<Seen>,
}

/// Attempts to get an adapter that is in use, some ten microseconds
const PATIENCE: usize = 1000;

impl Places {
    pub const fn new(on: fn(&dyn NetworkDriver) -> bool) -> Self {
        Self {
            all: [const { Place { driver: Spinlock::new(None), seen: Spinlock::new(None) } }; PLACES],
            roles: Spinlock::new(Roles { cable: None, radio: false, instances: 0 }),
            preferred: AtomicU64::new(0),
            on,
        }
    }

    pub fn seen(&self, at: usize) -> Option<Seen> {
        self.all[at].seen.lock().clone()
    }
    pub fn mac(&self, at: usize) -> Option<[u8; 6]> {
        self.all[at].seen.lock().as_ref().map(|s| s.mac)
    }
    /// The first adapter with a property, cables before the radio
    fn find(&self, wanted: impl Fn(&Seen) -> bool) -> Option<usize> {
        (RADIO + 1..PLACES).chain([RADIO]).find(|at| self.all[*at].seen.lock().as_ref().is_some_and(&wanted))
    }
    pub fn any(&self, wanted: impl Fn(&Seen) -> bool) -> bool {
        self.find(wanted).is_some()
    }
    /// A cable has the driver with this shown name.
    pub fn serves(&self, shown: &str) -> bool {
        (RADIO + 1..PLACES).any(|at| self.all[at].seen.lock().as_ref().is_some_and(|s| s.shown == shown))
    }
    /// Place of the preferred adapter
    pub fn preferred(&self) -> Option<usize> {
        match self.preferred.load(Ordering::Acquire) {
            0 => None,
            value => Some((value & 0xff) as usize),
        }
    }
    pub fn cable(&self) -> Option<usize> {
        self.roles.lock().cable
    }

    /// Call an adapter in its place.
    pub fn with<R>(&self, at: usize, f: impl FnOnce(&mut dyn NetworkDriver) -> R) -> Option<R> {
        self.all[at].driver.lock().as_mut().map(|d| f(d.as_mut()))
    }
    /// Call an adapter for something that takes long, without its lock. Its
    /// place is empty for everybody else until then. The driver comes back if
    /// the place was given up or taken by another one in the meantime.
    pub fn outside(&self, at: usize, f: impl FnOnce(&mut dyn NetworkDriver)) -> Option<Driver> {
        let instance = || self.all[at].seen.lock().as_ref().map(|s| s.instance);
        let (mut driver, before) = {
            let mut place = self.all[at].driver.lock();
            (place.take()?, instance())
        };
        f(driver.as_mut());
        let mut place = self.all[at].driver.lock();
        if place.is_some() || before.is_none() || instance() != before {
            return Some(driver);
        }
        *place = Some(driver);
        None
    }
    /// Call an adapter unless somebody else uses it for longer than a frame
    /// takes. `None` if so, `Some(None)` without an adapter.
    pub fn soon<R>(&self, at: usize, f: impl FnOnce(&mut dyn NetworkDriver) -> R) -> Option<Option<R>> {
        for _ in 0..PATIENCE {
            if let Some(mut driver) = self.all[at].driver.try_lock() {
                return Some(driver.as_mut().map(|d| f(d.as_mut())));
            }
            core::hint::spin_loop();
        }
        None
    }
    /// Call the preferred adapter. It cannot be another one than at the time
    /// its place was locked.
    pub fn with_preferred<R>(&self, f: impl FnOnce(&mut dyn NetworkDriver) -> R) -> Option<R> {
        loop {
            let value = self.preferred.load(Ordering::Acquire);
            if value == 0 {
                return None;
            }
            let mut driver = self.all[(value & 0xff) as usize].driver.lock();
            if self.preferred.load(Ordering::Acquire) == value {
                return driver.as_mut().map(|d| f(d.as_mut()));
            }
        }
    }
    /// Call the adapter with this address.
    pub fn with_mac<R>(&self, mac: [u8; 6], f: impl FnOnce(&mut dyn NetworkDriver) -> R) -> Option<R> {
        let at = self.find(|s| s.mac == mac)?;
        let mut driver = self.all[at].driver.lock();
        let d = driver.as_mut().filter(|d| d.get_mac() == mac)?;
        Some(f(d.as_mut()))
    }

    /// Ask an adapter for its link. True if something is different now.
    pub fn refresh(&self, at: usize) -> bool {
        if self.all[at].seen.lock().is_none() {
            return false;
        }
        let driver = self.all[at].driver.lock();
        let Some(d) = driver.as_ref() else { return false };
        let now = (d.get_mac(), d.link_up(), (self.on)(d.as_ref()));
        // Still under the lock of the driver, so both are of the same one.
        let mut seen = self.all[at].seen.lock();
        let Some(seen) = seen.as_mut() else { return false };
        let changed = (seen.mac, seen.link, seen.enabled) != now;
        (seen.mac, seen.link, seen.enabled) = now;
        changed
    }

    /// Publish the roles. Returns the preferred adapter.
    fn publish(&self, roles: &Roles) -> Option<Seen> {
        let at = if roles.radio { Some(RADIO) } else { roles.cable };
        let seen = at.and_then(|at| self.seen(at));
        let value = seen.as_ref().map_or(0, |s| s.instance << 8 | at.unwrap_or(0) as u64);
        self.preferred.store(value, Ordering::Release);
        seen
    }
    fn put(&self, roles: &mut Roles, at: usize, driver: Driver, mut seen: Seen) -> Option<Driver> {
        roles.instances += 1;
        seen.instance = roles.instances;
        let mut place = self.all[at].driver.lock();
        *self.all[at].seen.lock() = Some(seen);
        place.replace(driver)
    }
    fn clear(&self, at: usize) -> Option<Driver> {
        let mut place = self.all[at].driver.lock();
        *self.all[at].seen.lock() = None;
        place.take()
    }

    /// Add an adapter with a cable, in the place of the one with its address if
    /// there is one. The first one with a link is the preferred one. Without
    /// room it comes back.
    pub fn add(&self, driver: Driver, named: impl FnOnce(&[[u8; 6]], [u8; 6])) -> Result<Changed, Driver> {
        // The driver of a USB adapter stays when that is pulled out. Its address
        // is the one of the adapter that was plugged in now.
        for at in RADIO + 1..PLACES {
            self.refresh(at);
        }
        let seen = Seen::of(driver.as_ref(), (self.on)(driver.as_ref()));
        let mac = seen.mac;
        let mut roles = self.roles.lock();
        let cables = || (RADIO + 1..PLACES).map(|at| (at, self.seen(at)));
        let same = cables().find(|(_, s)| s.as_ref().is_some_and(|s| s.mac == mac));
        let Some((at, _)) = same.or_else(|| cables().find(|(_, s)| s.is_none())) else {
            return Err(driver);
        };
        let present: Vec<_> = cables().filter_map(|(_, s)| s).map(|s| s.mac).filter(|m| *m != mac).collect();
        named(&present, mac);
        let old = self.put(&mut roles, at, driver, seen);
        let stays = roles.cable.is_some_and(|c| c != at && self.seen(c).is_some_and(|s| s.link));
        if !stays {
            roles.cable = Some(at);
        }
        let preferred = self.publish(&roles).filter(|_| !stays && !roles.radio);
        // Before `roles`, which lets the thread be ended again
        drop(old);
        drop(roles);
        Ok(Changed { preferred })
    }
    /// The place is empty: the preferred cable is another one, with a link if
    /// possible.
    fn promote(&self, roles: &mut Roles) -> Option<Seen> {
        let left = || (RADIO + 1..PLACES).filter_map(|at| self.seen(at).map(|s| (at, s)));
        let next = left().find(|(_, s)| s.enabled && s.link).or_else(|| left().next());
        roles.cable = next.map(|(at, _)| at);
        self.publish(roles).filter(|_| !roles.radio)
    }
    /// Stop cables for good and remove them. That can take seconds, so it
    /// happens without a lock: the place of the adapter is empty for everybody
    /// else meanwhile. One that cannot stop comes back.
    pub fn retire(
        &self,
        goes: impl Fn(&Seen) -> bool,
        mut stop: impl FnMut(&mut dyn NetworkDriver) -> bool,
    ) -> Option<Changed> {
        let (mut found, mut preferred) = (false, None);
        for at in RADIO + 1..PLACES {
            let (mut driver, instance) = {
                let mut place = self.all[at].driver.lock();
                let instance = self.all[at].seen.lock().as_ref().filter(|s| goes(s)).map(|s| s.instance);
                // Also without a driver while that is started anew
                let Some((instance, driver)) = instance.and_then(|i| Some((i, place.take()?))) else { continue };
                (driver, instance)
            };
            let stopped = stop(driver.as_mut());
            found |= stopped;
            let mut roles = self.roles.lock();
            let mut place = self.all[at].driver.lock();
            let mut seen = self.all[at].seen.lock();
            // It may be gone by now, or another one came into the place.
            if place.is_some() || !seen.as_ref().is_some_and(|s| s.instance == instance) {
                if !stopped {
                    // Its adapter may still write to the memory of the driver.
                    core::mem::forget(driver);
                }
                continue;
            }
            if !stopped {
                *place = Some(driver);
                continue;
            }
            *seen = None;
            drop(seen);
            drop(place);
            if roles.cable == Some(at) {
                preferred = self.promote(&mut roles);
            }
        }
        found.then_some(Changed { preferred })
    }
    /// Remove cables, without stopping them. Also one whose driver is out of
    /// its place at the moment: it does not come back then.
    pub fn remove(&self, goes: impl Fn(&Seen) -> bool) -> Option<Changed> {
        let mut roles = self.roles.lock();
        let (mut found, mut lost) = (false, false);
        for at in RADIO + 1..PLACES {
            if !self.seen(at).is_some_and(|s| goes(&s)) {
                continue;
            }
            drop(self.clear(at));
            found = true;
            lost |= roles.cable == Some(at);
        }
        let preferred = if lost { self.promote(&mut roles) } else { None };
        found.then_some(Changed { preferred })
    }
    /// Take a cable out of use, but keep its driver. Without one if somebody
    /// starts or stops it at the moment, who finds its place given up then.
    pub fn take(&self, goes: impl Fn(&Seen) -> bool) -> Option<(Option<Driver>, Changed)> {
        let mut roles = self.roles.lock();
        let at = (RADIO + 1..PLACES).find(|at| self.seen(*at).is_some_and(|s| goes(&s)))?;
        let driver = self.clear(at);
        let preferred = if roles.cable == Some(at) { self.promote(&mut roles) } else { None };
        Some((driver, Changed { preferred }))
    }

    pub fn add_radio(&self, driver: Driver) -> bool {
        let seen = Seen::of(driver.as_ref(), (self.on)(driver.as_ref()));
        let mut roles = self.roles.lock();
        if self.seen(RADIO).is_some() {
            drop(driver);
            return false;
        }
        self.put(&mut roles, RADIO, driver, seen);
        self.publish(&roles);
        true
    }
    /// The preferred radio stays.
    pub fn remove_radio(&self, name: &str) -> bool {
        let roles = self.roles.lock();
        if roles.radio || !self.seen(RADIO).is_some_and(|s| s.name == name) {
            return false;
        }
        drop(self.clear(RADIO));
        true
    }

    /// Make an adapter the preferred one. `before` runs once it is certain,
    /// before anybody uses the new one.
    pub fn prefer(&self, mac: [u8; 6], before: impl FnOnce(&Seen, bool)) -> bool {
        let mut roles = self.roles.lock();
        let radio = self.seen(RADIO).is_some_and(|s| s.mac == mac);
        let at = if radio { Some(RADIO) } else { self.find(|s| s.mac == mac) };
        let Some((at, seen)) = at.and_then(|at| Some((at, self.seen(at)?))) else { return false };
        before(&seen, radio);
        roles.radio = radio;
        if !radio {
            roles.cable = Some(at);
        }
        self.publish(&roles);
        true
    }
    /// Change between radio and cable, also if there is no adapter for it.
    pub fn choose(&self, radio: bool, before: impl FnOnce(Option<&Seen>)) {
        let mut roles = self.roles.lock();
        let at = if radio { Some(RADIO) } else { roles.cable };
        before(at.and_then(|at| self.seen(at)).as_ref());
        roles.radio = radio;
        self.publish(&roles);
    }
}
