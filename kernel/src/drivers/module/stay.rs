//! Drivers that stay on this computer after a visit of Remote Driver
//! Assistance, until anyOS has its own for the device. Each has a permission for
//! this computer, checked again at every start. `drivers/module/stay.rs` has the
//! rules for one that stops the computer.
//!
//! During a visit they are not loaded, so that a better one can be tried.
use super::{live, own, services, signed, store::{Kept, Refused, Rules, State, Store}};
use crate::{crypto::sha256::sha256, fs::vfs};
#[cfg(feature = "visit-drivers")]
use super::trying;
use alloc::{format, string::String, vec::Vec};
use signed::{At, Permit, Purpose, INTERFACE};

const PARENT: &str = "/System/var/assist";
/// Random and made once. It names this installation for permissions.
const COMPUTER: &str = "/System/var/assist/computer";
const LIST: &str = "/System/var/assist/drivers/list";
/// An entry has the name of its driver, a hyphen and this much of the checksum.
/// So a new version never touches the file of the one before.
const MARK: usize = 8;
/// The signer allows no longer names.
const LONGEST: usize = 40;

static STAY: Store = Store::new(Rules {
    folder: "/System/var/assist/drivers",
    list: LIST,
    parse: Kept::parse,
    text: Kept::text,
    judge: Kept::after_start,
    check: |name, data| check(name, data).map(|_| ()).map_err(String::from),
    begin,
    from: "stays from a visit",
    proved: "drivers of a visit",
});

fn number(file: Vec<u8>) -> Option<[u8; 16]> {
    file.try_into().ok().filter(|n| *n != [0; 16])
}
fn computer() -> Option<[u8; 16]> {
    super::kept::read(PARENT, COMPUTER).and_then(number)
}

/// For this computer and these services, whatever became of the device.
fn permitted(data: &[u8]) -> Result<(Permit, usize), &'static str> {
    let (permit, file) = signed::open(data)?;
    let Purpose::Stay { computer: whose, interface } = &permit.purpose else {
        return Err("the permission is not for staying");
    };
    if computer().as_ref() != Some(whose) {
        return Err("the permission is for another computer");
    }
    if *interface != INTERFACE {
        return Err("this version of anyOS has other services for drivers");
    }
    signed::withdrawn(&permit)?;
    Ok((permit, file))
}
fn entry(permit: &Permit) -> String {
    format!("{}-{}", permit.name, &signed::hex(&permit.sum)[..MARK])
}
/// Of the driver, as people know it.
fn plain(entry: &str) -> &str {
    entry.len().checked_sub(MARK + 1).and_then(|end| entry.get(..end)).unwrap_or(entry)
}
fn check(name: &str, data: &[u8]) -> Result<Permit, &'static str> {
    let (permit, _) = permitted(data)?;
    if entry(&permit) != name || own::known(name) {
        return Err("another driver has the same name");
    }
    signed::device(&permit)?;
    Ok(permit)
}

fn begin(name: &str, data: &[u8]) {
    let Ok((permit, file)) = permitted(data) else { return };
    signed::grant(name, permit.at);
    live::start_kept(name, &data[file..]);
}

fn visiting() -> bool {
    #[cfg(feature = "driver-visit")]
    return super::visit::state().is_some();
    #[cfg(not(feature = "driver-visit"))]
    false
}

pub(super) fn any() -> bool {
    vfs::lstat(LIST).is_ok()
}

/// Goes on in a thread, because the drivers of anyOS choose their devices first.
pub(super) fn start() {
    static NOTHING: () = ();
    fn later(_: usize) {
        if visiting() {
            return;
        }
        // Nobody can answer the question of a visit that is over.
        decline();
        live::settle();
        // That takes a while, and a visit may have begun meanwhile.
        if !visiting() {
            STAY.start(|_| false);
        }
    }
    if !services::thread(later, &NOTHING) {
        crate::serial_println!("Module: no thread for drivers of a visit");
    }
}
pub(super) fn leaving() {
    STAY.leaving();
}
pub(super) fn sound() -> bool {
    STAY.sound()
}

/// Name, device, state and reason of each, separated by tabs.
pub fn list() -> String {
    let line = |(name, state, why, _): super::store::Line| {
        let device = STAY.read(&name).and_then(|data| signed::open(&data).ok()).map_or(String::new(), |(p, _)| {
            format!("{:02x}:{:02x}.{:x} {:04x}:{:04x}", p.at.0, p.at.1, p.at.2, p.vendor, p.device)
        });
        format!("{}\t{device}\t{state}\t{why}\n", plain(&name))
    };
    STAY.lines().into_iter().map(line).collect()
}

/// By an administrator. One that runs stays until the next start.
pub fn remove(name: &str) -> bool {
    let entry = STAY.with(|known| known.kept.list.iter().find(|e| e.state != State::Offered && plain(&e.name) == name).map(|e| e.name.clone()));
    entry.is_some_and(|entry| STAY.remove(&entry) == 0)
}
/// By an administrator: a blocked one loads with the next start again. If the
/// computer stops once more, it is blocked at once.
pub fn retry(name: &str) -> bool {
    STAY.with(|known| {
        let Some(at) = known.kept.list.iter().position(|e| plain(&e.name) == name && e.state == State::Blocked) else { return false };
        let mut entry = known.kept.list.remove(at);
        entry.state = State::On;
        entry.why.clear();
        // The one that was added last is the first to be blocked.
        known.kept.list.push(entry);
        known.kept.stops = 1;
        STAY.save(known)
    })
}

/// What a permission to stay has to name: number of this computer, line break,
/// version of the services. The number is made when it is needed first.
#[cfg(feature = "visit-drivers")]
pub fn wanted() -> String {
    // A new number would make all permissions of this computer worthless.
    let Ok(file) = super::kept::find(PARENT, COMPUTER) else { return String::new() };
    let number = file.and_then(number).or_else(|| {
        let mut number = [0; 16];
        crate::random::fill_random(&mut number);
        super::kept::write(PARENT, COMPUTER, &number).then_some(number)
    });
    number.map_or(String::new(), |n| format!("{}\n{INTERFACE}", signed::hex(&n)))
}

/// A driver that runs in this visit may stay if the person agrees.
#[cfg(feature = "visit-drivers")]
pub fn offer(data: &[u8]) -> Result<(), String> {
    let (permit, _) = permitted(data)?;
    if !visiting() || !trying::runs(&permit) {
        return Err("only a driver that runs in this visit can stay".into());
    }
    if permit.name.len() > LONGEST || !live::valid(&permit.name) {
        return Err("the name does not fit".into());
    }
    let name = entry(&permit);
    // The very same one stays already, and an answer of no must not remove it.
    if STAY.with(|known| known.kept.list.iter().any(|e| e.name == name && e.state != State::Offered && e.state != State::Blocked)) {
        return Ok(());
    }
    STAY.add(&name, data, State::Offered).map_err(|refused| match refused {
        Refused::Full => "too many drivers stay on this computer".into(),
        Refused::Disk => "the disk could not be written".into(),
        Refused::Unreadable => "the list of drivers that stay cannot be read".into(),
    })
}

fn device(entry: &str) -> Option<(At, String)> {
    let (permit, _) = signed::open(&STAY.read(entry)?).ok()?;
    Some((permit.at, format!("{:04x}:{:04x}", permit.vendor, permit.device)))
}

/// What an administrator is asked: names and devices of the drivers that were
/// offered. No more than the question has room for, then how many there are
/// besides. Empty if there are none, or one cannot be read. The second part
/// changes with every file, also if the text stays the same.
pub fn question() -> (String, [u8; 32]) {
    let (offered, about) = STAY.with(|known| {
        let offered = known.kept.list.iter().filter(|e| e.state == State::Offered).map(|e| e.name.clone());
        (offered.collect::<Vec<_>>(), sha256(known.kept.offered().as_bytes()))
    });
    let mut text = String::new();
    for (n, name) in offered.iter().enumerate() {
        let Some((_, device)) = device(name) else { return (String::new(), about) };
        let one = format!("{}{} {device}", if n > 0 { ", " } else { "" }, plain(name));
        let rest = offered.len() - n;
        if text.len() + one.len() + if rest > 1 { 4 } else { 0 } > 63 {
            text += &format!(" +{rest}");
            break;
        }
        text += &one;
    }
    (text, about)
}

/// An administrator agreed to the question with this second part.
pub fn agreed(about: &[u8; 32]) -> bool {
    answer(Some(about))
}
/// The drivers that were offered do not stay.
pub fn decline() -> bool {
    answer(None)
}

/// False if it could not be kept. Then everything is as before.
fn answer(agreed: Option<&[u8; 32]>) -> bool {
    STAY.with(|known| {
        let offered = known.kept.offered();
        if offered.is_empty() {
            return agreed.is_none();
        }
        // One that came after the question was not agreed to.
        if agreed.is_some_and(|about| *about != sha256(offered.as_bytes())) {
            return false;
        }
        let places: Vec<(String, Option<At>)> = known.kept.list.iter().map(|e| (e.name.clone(), device(&e.name).map(|d| d.0))).collect();
        let place = |name: &str| places.iter().find(|p| p.0 == name).and_then(|p| p.1);
        let same = |old: &str, new: &str| plain(old) == plain(new) || place(old).is_some() && place(old) == place(new);
        let before = known.kept.clone();
        known.kept.decide(agreed.is_some(), same);
        if !STAY.save(known) {
            known.kept = before;
            return false;
        }
        // Only now, so that a full disk costs no driver that worked.
        places.iter().filter(|p| !known.kept.list.iter().any(|e| e.name == p.0)).for_each(|p| STAY.delete(&p.0));
        true
    })
}
