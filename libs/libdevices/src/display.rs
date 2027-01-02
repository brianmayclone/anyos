//! Windows packages of graphics cards. They hold gigabytes and the libraries
//! for programs. `activate` starts one in the running system: the kernel moves
//! the desktop to the driver, and back if no picture comes. The kernel deletes
//! the request before it loads the driver, and `cards` remembers a driver
//! that failed and what the user has answered. An administrator can also ask for one test at the next start.
use super::{
    cards, sight, t,
    windows::{administrator, changed, choice, exists, failed, file_name, folder, load, locate, Result},
};
use alloc::{format, string::String, vec::Vec};
use anyos_std::{fs, println, process, sys};
use libinf::{
    signature::{Catalog, Crypto},
    Hardware, Inf, Setup,
};
pub use libwindrivers::attempts::{Answer, Rule};
use libwindrivers::{
    attempts::{self, Kept, State, Step},
    package, Digests,
};

/// Largest file of a graphics package
pub(crate) const FILE_LIMIT: u32 = 256 << 20;
/// Space that stays free on the disk
const SPARE: u64 = 1 << 30;
/// The kernel reads one line: `bb:dd.f vvvv:dddd ssss:vvvv rr sha256`, with the
/// place, the device, the board and its vendor, the revision and the
/// checksum of the driver.
const REQUEST: &str = "/System/Drivers/nt.display";

/// This card works, without 3D, and the driver of its maker would change that.
/// It moves the screen to another driver, so it only comes if somebody asks for
/// it. Intel cards follow once their picture and the way back are proven.
pub fn on_request(card: &sys::DriverTarget) -> bool {
    card.basic_picture && matches!(card.id[0], 0x10de | 0x1002)
}
/// The same for the card at a place, if no package for it is there yet
pub fn plain(at: [u8; 3]) -> bool {
    sys::driver_targets().iter().any(|t| t.place == at && on_request(t) && !exists(&folder(t.id)))
}

/// Where a file of the package is. Vendors store some as `name.dl_`, a cabinet
/// with one file or a file packed alone.
pub(crate) fn source<'a>(files: &'a [String], name: &str) -> Option<&'a String> {
    locate(files, name).or_else(|| locate(files, &format!("{}_", name.get(..name.len().checked_sub(1)?)?)))
}
/// A file of the package as it is stored
pub(crate) fn contents(files: &[String], name: &str) -> Option<Vec<u8>> {
    let path = source(files, name)?;
    let data = load(path, FILE_LIMIT)?;
    if file_name(path).eq_ignore_ascii_case(name) {
        return Some(data);
    }
    if data.starts_with(b"SZDD") {
        return libcab::szdd::open(&data, FILE_LIMIT as usize);
    }
    let cabinet = libcab::Cabinet::open(&data)?;
    let [file] = &cabinet.files[..] else { return None };
    Some(cabinet.data(file).to_vec())
}

/// Enough space for the package beside the present one
pub(crate) fn room(files: &[String], setup: &Setup) -> Result<()> {
    let size = |name: &String| {
        let Some(path) = source(files, name) else { return FILE_LIMIT.into() };
        let stored = fs::full_size(path, u32::MAX);
        // A file packed alone tells its size. Packages hold a hundred of them.
        match file_name(path).eq_ignore_ascii_case(name) {
            true => stored,
            false => start(path).and_then(|b| libcab::szdd::size(&b)).map_or(FILE_LIMIT.into(), |n| n as u64),
        }
    };
    let sum = setup.needed().map(size).fold(SPARE, u64::saturating_add);
    if fs::statfs("/").is_some_and(|s| s.free_bytes >= sum) {
        return Ok(());
    }
    Err(format!(
        "{} {} MiB",
        t("Not enough free disk space. Needed:", "Zu wenig freier Speicherplatz. Benötigt:"),
        sum >> 20
    ))
}
/// The first bytes of a file
fn start(path: &str) -> Option<[u8; 14]> {
    let mut bytes = [0; 14];
    let mut file = fs::File::open(path).ok()?;
    let mut done = 0;
    while done < bytes.len() {
        match fs::Read::read(&mut file, &mut bytes[done..]).ok()? {
            0 => return None,
            n => done += n,
        }
    }
    Some(bytes)
}

/// Installed graphics driver of a device, checked against its signature again
fn driver(device: &Hardware) -> Option<Vec<u8>> {
    let folder = folder([device.vendor, device.device]);
    let entries = fs::read_dir(&folder).ok()?;
    let files: Vec<String> =
        entries.filter(|e| e.is_file()).map(|e| format!("{folder}/{}", e.name)).collect();
    let path = files.iter().find(|p| p.to_ascii_lowercase().ends_with(".inf"))?;
    let bytes = fs::read_to_vec(path).ok()?;
    let inf = Inf::parse(&bytes)?;
    let setup = inf.setup(&inf.find(device)?).filter(|s| s.display)?;
    let list = fs::read_to_vec(locate(&files, &inf.catalog())?).ok()?;
    let signed = Catalog::verify::<Digests>(&list)?;
    let image = fs::read_to_vec(locate(&files, &setup.image)?).ok()?;
    (signed.covers::<Digests>(&bytes) && signed.covers::<Digests>(&image)).then_some(image)
}
/// The package installed for this device is one for graphics.
pub fn installed(id: [u16; 2]) -> bool {
    choice(&folder(id)).split(|b| *b == b'\n').any(|l| l == package::DISPLAY.trim_end().as_bytes())
}

fn line(at: [u8; 3], device: &Hardware, sum: &[u8; 32]) -> String {
    let [bus, slot, function] = at;
    let [vendor, board] = device.subsystem.unwrap_or([0; 2]);
    let mut text = format!(
        "{bus:02x}:{slot:02x}.{function} {:04x}:{:04x} {:04x}:{:04x} {:02x} ",
        device.vendor, device.device, board, vendor, device.revision
    );
    for byte in sum {
        text.push_str(&format!("{byte:02x}"));
    }
    text.push('\n');
    text
}
/// Ask for one test of the installed driver at the next start.
pub fn request(at: [u8; 3], device: &Hardware) -> Result<()> {
    administrator()?;
    // The kernel ignores such an order.
    if attempts::rule([device.vendor, device.device]) == Rule::Never {
        return Err(not_startable().into());
    }
    let sum = stored_sum(device).ok_or_else(changed)?;
    order(at, device, &sum, "")
}
/// With " live" at its end only the running kernel takes the order. One that a
/// power cut leaves behind starts nothing.
fn order(at: [u8; 3], device: &Hardware, sum: &[u8; 32], kind: &str) -> Result<()> {
    let text = format!("{}{kind}\n", line(at, device, sum).trim_end());
    let saved = fs::write_bytes(REQUEST, text.as_bytes()).is_ok()
        && fs::read_to_vec(REQUEST).is_ok_and(|b| b == text.as_bytes());
    fs::sync();
    if saved {
        return Ok(());
    }
    fs::unlink(REQUEST);
    Err(failed())
}
/// Give the kernel the order and start the driver. None if the order cannot be
/// stored. All cards share the file of the order, so when two start at the same
/// time one can lose its own. The kernel finds no order for the card then and has
/// done nothing, so that one tries again.
fn start_ordered(at: [u8; 3], device: &Hardware, sum: &[u8; 32], boot: bool) -> Option<i32> {
    const NO_ORDER: i32 = -19;
    let mut result = None;
    for turn in 0..10 {
        if turn > 0 {
            // Not in step with the other card
            process::sleep(150 + 40 * u32::from(at[1] % 8));
        }
        if order(at, device, sum, " live").is_err() {
            continue;
        }
        let answer = if boot { sys::start_boot_display(at) } else { sys::start_windows_driver(at) };
        result = Some(answer);
        if answer != NO_ORDER {
            break;
        }
    }
    // An order that is still there is the one of another card, except after an error.
    let mine = format!("{} live\n", line(at, device, sum).trim_end());
    if fs::read_to_vec(REQUEST).is_ok_and(|text| text == mine.as_bytes()) {
        fs::unlink(REQUEST);
        fs::sync();
    }
    result
}
/// What became of a driver that was to start now
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Live {
    /// It runs. If the card shows the desktop, that is on it.
    Active,
    /// It is stored. anyOS cannot use it for this card yet, or the user does not
    /// want that.
    Kept,
    /// Another Windows driver has the card until the next start.
    Restart,
    /// It did not work, now or before. The former driver shows the desktop.
    Failed,
}
/// How long a driver has to draw or do its work before it has passed
const STEADY_SECONDS: u32 = 30;
/// After that time a crash does not count against it any more.
const LONG_SECONDS: u32 = 600;

fn state(at: [u8; 3]) -> String {
    sys::windows_driver_status(at).map_or_else(String::new, |[_, state]| state)
}
fn alive(at: [u8; 3]) -> bool {
    matches!(state(at).as_str(), "running" | "starting")
}
/// A card without the desktop starts in the background. The kernel ends a driver
/// that takes longer.
fn started(at: [u8; 3]) -> Live {
    for _ in 0..1300 {
        if state(at) != "starting" {
            break;
        }
        process::sleep(100);
    }
    if state(at) == "running" { Live::Active } else { Live::Failed }
}
fn stored_sum(device: &Hardware) -> Option<[u8; 32]> {
    driver(device).map(|image| Digests::sha256(&image))
}
/// Let programs know which cards have a running driver, see
/// `/System/Drivers/nt.running`.
pub fn announce() {
    let tid = process::spawn("/System/bin/wxe", "wxe --refresh-graphics");
    if tid != 0 && tid != u32::MAX {
        process::waitpid(tid);
    }
}
/// What the settings of a card show
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct CardState {
    pub rule: Rule,
    pub answer: Answer,
    /// The stored version did not work.
    pub given_up: bool,
    /// anyOS can use the driver for this card in the place where it is.
    pub usable: bool,
}
impl CardState {
    pub fn enabled(&self) -> bool {
        self.usable && !self.given_up && self.answer != Answer::No
    }
}
/// Reads and checks the stored driver. `None` without one.
pub fn card(at: [u8; 3], device: &Hardware) -> Option<CardState> {
    let id = [device.vendor, device.device];
    let sum = stored_sum(device)?;
    let kept = cards::read(at);
    let rule = attempts::rule(id);
    Some(CardState {
        rule,
        answer: kept.answer(id, &sum),
        // While it is tried the record says so too.
        given_up: attempts::next(rule, &kept, id, &sum) == Step::GivenUp && !alive(at),
        usable: rule != Rule::Never && sys::windows_display_usable(at),
    })
}
/// The user switches the driver of a card on or off. Only an administrator can. It does not start or stop here.
pub fn answer(at: [u8; 3], device: &Hardware, answer: Answer) -> Result<()> {
    administrator()?;
    let sum = stored_sum(device).ok_or_else(changed)?;
    if cards::answer(at, [device.vendor, device.device], sum, answer) { Ok(()) } else { Err(failed()) }
}
/// Start the installed driver of a card in the running system, if that is allowed.
/// Every way to a start but `request` ends here. Takes some seconds.
pub fn activate(at: [u8; 3], device: &Hardware) -> Live {
    activate_for(at, device, false)
}
/// The service manager runs this once before sign-in.
pub fn activate_boot(at: [u8; 3], device: &Hardware) -> Live {
    activate_for(at, device, true)
}
pub fn shows_desktop(at: [u8; 3]) -> bool {
    sys::windows_display_owner(at)
}
fn activate_for(at: [u8; 3], device: &Hardware, boot: bool) -> Live {
    // Reading a driver takes long.
    if attempts::rule([device.vendor, device.device]) == Rule::Never || !sys::windows_display_usable(at) {
        return Live::Kept;
    }
    let Some(sum) = stored_sum(device) else { return Live::Failed };
    attempt_for(at, device, sum, boot)
}
/// `activate` for a driver whose signature and checksum are known. The kernel
/// compares the checksum again. Tests use it for drivers of their own.
pub fn attempt(at: [u8; 3], device: &Hardware, sum: [u8; 32]) -> Live {
    attempt_for(at, device, sum, false)
}
fn attempt_for(at: [u8; 3], device: &Hardware, sum: [u8; 32], boot: bool) -> Live {
    let id = [device.vendor, device.device];
    let rule = attempts::rule(id);
    if rule == Rule::Never || !sys::windows_display_usable(at) {
        return Live::Kept;
    }
    let before = cards::read(at);
    // This version runs already, or another program starts it.
    if alive(at) && matches!(before.about(id), Kept::Known(r) if r.sum == sum && r.answer != Answer::No) {
        return started(at);
    }
    let trying = match attempts::next(rule, &before, id, &sum) {
        Step::Start(record) => record,
        Step::GivenUp => return Live::Failed,
        Step::Off | Step::Never => return Live::Kept,
    };
    // Without the note a crash could repeat itself for ever.
    if !cards::write(at, &trying) {
        cards::restore(at, &before);
        return Live::Failed;
    }
    let Some(result) = start_ordered(at, device, &sum, boot) else {
        cards::restore(at, &before);
        return Live::Failed;
    };
    let mut end = match result {
        0 => Live::Active,
        // The order did not reach the card, or it cannot be used there.
        -38 | -19 => Live::Kept,
        -95 => Live::Restart,
        _ => Live::Failed,
    };
    if end == Live::Active {
        end = started(at);
    }
    match end {
        Live::Failed => cards::failed(at, &trying),
        // It was not tried.
        Live::Kept | Live::Restart => cards::restore(at, &before),
        // `watch` decides whether it works.
        Live::Active => {
            announce();
            let [bus, slot, function] = at;
            let command = format!("driverctl graphics-watch {bus:02x}:{slot:02x}.{function}");
            let tid = process::spawn("/System/bin/driverctl", &command);
            tid != 0 && tid != u32::MAX && process::detach(tid)
        }
    };
    end
}
/// Stay with a driver that has started. True once it has failed, false if the
/// user removed or replaced it. If this ends early, the driver has not passed.
pub fn watch(at: [u8; 3], device: &Hardware) -> bool {
    let id = [device.vendor, device.device];
    let Some(sum) = stored_sum(device) else { return false };
    let record = || match cards::read(at).about(id) {
        Kept::Known(r) if r.sum == sum => Some(r),
        _ => None,
    };
    let failed = || {
        let present = stored_sum(device) == Some(sum);
        // The user can have stopped it. Then it did not fail.
        let Some(r) = record().filter(|r| present && r.answer != Answer::No) else { return false };
        cards::write(at, &r.with(State::Failed));
        announce();
        true
    };
    let mut asked = (shows_desktop(at) && !cards::seen(at, id, &sum)).then(|| sight::Question::ask(at));
    let mut seconds = 0;
    // A driver passes only if it stays and its picture was seen.
    while seconds < STEADY_SECONDS || asked.is_some() {
        process::sleep(1000);
        seconds += 1;
        if state(at) != "running" {
            if let Some(question) = asked {
                question.close();
            }
            return failed();
        }
        match asked.as_mut().and_then(sight::Question::answer) {
            None => {}
            Some(true) => {
                cards::note_seen(at, id, &sum);
                println!("graphics: somebody has seen the picture");
                asked = None;
            }
            Some(false) => {
                // If the user has removed it meanwhile, the restart is still right.
                if let Some(r) = record() {
                    cards::failed(at, &r);
                }
                sight::restart();
            }
        }
    }
    let Some(passed) = record().filter(|r| matches!(r.state, State::Trying | State::TryingAgain)) else {
        return false;
    };
    let mut seen = sys::windows_driver_revision();
    cards::write(at, &passed.passed());
    if state(at) != "running" {
        return failed();
    }
    let mut seconds = STEADY_SECONDS;
    loop {
        process::sleep(2000);
        let now = sys::windows_driver_revision();
        if now != seen && state(at) != "running" {
            return failed();
        }
        seen = now;
        seconds = seconds.saturating_add(2);
        if seconds >= LONG_SECONDS && seconds < LONG_SECONDS + 2 {
            if let Some(r) = record().filter(|r| matches!(r.state, State::Works | State::WorksAgain)) {
                cards::write(at, &r.with(State::Good));
            }
        }
    }
}
impl Live {
    /// The answer of the updater, see `windows::message`
    pub fn answer(self) -> &'static str {
        match self {
            Self::Active => "GRAPHICS STARTED",
            Self::Kept => "GRAPHICS STORED",
            Self::Restart => "GRAPHICS WAITS",
            Self::Failed => "GRAPHICS FAILED",
        }
    }
}
pub fn outcome(live: Live) -> &'static str {
    match live {
        Live::Active => t("Installed and in use.", "Installiert und in Benutzung."),
        Live::Kept => stored(),
        Live::Restart => t(
            "Installed. Restart the computer to use it.",
            "Installiert. Starte den Computer neu, um ihn zu benutzen.",
        ),
        Live::Failed => t(
            "The driver did not work. anyOS uses the previous display and does not try this version again.",
            "Der Treiber hat nicht funktioniert. anyOS nutzt die bisherige Anzeige und versucht diese Fassung nicht noch einmal.",
        ),
    }
}
/// A test of this device is planned.
pub fn requested(id: [u16; 2]) -> bool {
    let device = format!("{:04x}:{:04x}", id[0], id[1]);
    fs::read_to_string(REQUEST).is_ok_and(|text| text.split(' ').nth(1) == Some(&device))
}
/// Whether programs may offer the test. A
/// test that is planned can always be called off.
pub fn testable(id: [u16; 2]) -> bool {
    attempts::rule(id) != Rule::Never || requested(id)
}
/// Call off the test of a device.
pub fn cancel(id: [u16; 2]) -> Result<()> {
    if requested(id) {
        fs::unlink(REQUEST);
        fs::sync();
        if exists(REQUEST) {
            return Err(failed());
        }
    }
    Ok(())
}

fn not_startable() -> &'static str {
    t(
        "anyOS does not start drivers of this graphics card. The test is not possible.",
        "anyOS startet keine Treiber dieser Grafikkarte. Der Test ist nicht möglich.",
    )
}
pub fn stored() -> &'static str {
    t(
        "Stored, but not in use. Your screen works without it.",
        "Abgelegt, aber nicht in Benutzung. Dein Bildschirm geht auch ohne.",
    )
}
/// It was switched off while the screen needs it.
pub fn later() -> &'static str {
    t(
        "Switched off. Restart the computer, until then the screen needs the driver.",
        "Ausgeschaltet. Starte den Computer neu, bis dahin braucht der Bildschirm den Treiber.",
    )
}
pub fn removed() -> &'static str {
    t(
        "Removed. anyOS uses its own display again.",
        "Entfernt. anyOS nutzt wieder seine eigene Anzeige.",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn request_names_place_board_and_driver() {
        let device =
            Hardware { usb: false, vendor: 0x10de, device: 0x2b85, subsystem: Some([0x1458, 0x4199]), revision: 0xa1 };
        let text = line([1, 0, 0], &device, &[0xab; 32]);
        assert_eq!(text, format!("01:00.0 10de:2b85 4199:1458 a1 {}\n", "ab".repeat(32)));
    }
}
