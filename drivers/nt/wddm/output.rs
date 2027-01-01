// SPDX-License-Identifier: MIT
//! The picture on an output, for both kinds of drivers. Those that only show get
//! memory of the computer with each change. For those with 3D the picture is
//! memory of the card, which the output reads, and the card itself copies the
//! changes there.
use super::{
    abi::ddi,
    abi_full::Place,
    adapter::Adapter,
    engine::{self, Engine},
    ground::Kernel,
    memory::abi::{query, Query},
    planes::{Abilities, ABILITIES},
    present::{self, Driver, Picture, Plan, Primary, Rect},
};
use super::super::{context, memory::Run};
use alloc::{format, string::String};
use core::{
    cell::{Cell, RefCell},
    sync::atomic::{AtomicU32, Ordering},
};

pub(super) struct Output {
    pub(super) width: u32,
    pub(super) height: u32,
    shown: present::Screen,
    /// With 3D only
    card: Option<RefCell<engine::Screen<Run>>>,
    turns: Option<Cell<Turns>>,
}

/// Where the next picture is on its way to the monitor
#[derive(Clone, Copy)]
enum Step {
    Ready,
    /// The card draws it where nobody sees it.
    Drawn,
    /// The output has it from its next turn on: since when, and the clock at that time
    Given(u64, u32),
}
#[derive(Clone, Copy)]
struct Turns {
    step: Step,
    number: u64,
    /// Pictures whose turn nobody reported, and the longest call in milliseconds
    silent: u64,
    longest: u64,
    /// The card failed so often at this picture.
    failed: u32,
    /// Pictures that the driver reported by their number
    named: u64,
    /// The picture with this number is read back.
    checked: u64,
}
/// So long a picture waits for the report that it is seen.
const TURN_MS: u64 = 50;
/// The card may fail so often at one picture. Then the standard display has to do.
const FAILURES: u32 = 3;
/// So many pictures come between two lines of the log.
const TOLD: u64 = 3600;
/// So many pictures after a start one is read back, and in tests with a real card one for each line of the log
const CHECKED: u64 = 30;

fn now() -> u64 {
    crate::arch::x86::pit::elapsed_100ns() / 10_000
}

/// The driver may ask for more in these calls, so they go through the engine.
/// What newer functions it has comes with it.
struct Through<'a>(RefCell<&'a mut Engine<Kernel>>, Newer);
#[derive(Clone, Copy)]
struct Newer {
    timings: bool,
    planes: bool,
}
impl Newer {
    /// Windows asks every driver for its abilities, too. Without a clear no, a driver
    /// that has the function for planes wants it.
    fn of(adapter: &Adapter, engine: &mut Engine<Kernel>) -> Self {
        static INPUT: u32 = 0;
        let mut words = [0u64; ABILITIES];
        let question = Query {
            kind: query::DRIVER_CAPS,
            input: &raw const INPUT as u64,
            input_bytes: 4,
            output: words.as_mut_ptr() as u64,
            output_bytes: size_of_val(&words) as u32,
            ..Default::default()
        };
        let status = engine.ask_mode(Place::QueryAdapterInfo, &raw const question as u64);
        let told = Abilities::read(&words).filter(|_| status == 0);
        let there = adapter.has_place(Place::SetVidPnSourceAddressWithMultiPlaneOverlay3);
        let planes = there && told.is_none_or(|t| t.planes);
        crate::serial_println!(
            "NT display: abilities {:#x}, {:x?}, function for planes {}, used {}", status, told, there, planes
        );
        Self { timings: adapter.has_place(Place::SetTimingsFromVidPn), planes }
    }
}
impl Driver for Through<'_> {
    unsafe fn call(&self, function: usize, argument: *mut u64) -> Option<u32> {
        let place = match function {
            ddi::VIDPN_SUPPORTED => Place::IsSupportedVidPn,
            ddi::VIDPN_MODALITY => Place::EnumVidPnCofuncModality,
            ddi::VIDPN_VISIBILITY => Place::SetVidPnSourceVisibility,
            ddi::VIDPN_COMMIT => Place::CommitVidPn,
            present::ddi::ADDRESS => Place::SetVidPnSourceAddress,
            present::ddi::PLANES if self.1.planes => Place::SetVidPnSourceAddressWithMultiPlaneOverlay3,
            present::ddi::TIMINGS if self.1.timings => Place::SetTimingsFromVidPn,
            _ => return None,
        };
        let status = self.0.borrow_mut().ask_mode(place, argument as u64);
        // Only the answer to the first question is in the second word.
        let yes = if function == ddi::VIDPN_SUPPORTED { *argument.add(1) as u8 } else { 1 };
        // Pictures come all the time.
        static PICTURES: AtomicU32 = AtomicU32::new(0);
        if function == present::ddi::PLANES && PICTURES.fetch_add(1, Ordering::Relaxed) > 8 {
            if status != 0 {
                context::outside(|| context::pause(1));
            }
            return Some(status);
        }
        crate::serial_println!(
            "NT display: mode, step {} answers {:#x}, yes {}, refused before (how often, last) {:x?}, lists of signals begun and handed over {:?}",
            function, status, yes, super::vidpn::refusals(), super::vidpn::lists()
        );
        if function == present::ddi::PLANES && status != 0 {
            crate::serial_println!("NT display: answer about planes {:#x}", argument.add(1).read() as u32);
            context::outside(|| context::pause(1));
        }
        Some(status)
    }
}

fn primary(p: engine::Scanout) -> Primary {
    Primary { allocation: p.allocation, segment: p.segment.number(), address: p.address, context: p.context }
}
/// Everything that can fail without a change to the output comes first.
fn on_card(
    engine: &mut Engine<Kernel>, newer: Newer, source: u32, target: u32, wanted: (u32, u32),
) -> Result<(present::Screen, engine::Screen<Run>), String> {
    let plan = Plan::new(&Through(RefCell::new(engine), newer), source, target, wanted)?;
    crate::serial_println!("NT display: signal {}", plan.signal);
    let mode = engine::Mode { width: plan.width, height: plan.height, refresh: plan.refresh, source, node: engine.picture_node() };
    let screen = engine.add_screen(mode).map_err(|why| format!("no memory for the picture, {why:?}"))?;
    let place = match engine.scanout(&screen) {
        Ok(place) => primary(place),
        Err(why) => {
            engine.remove_screen(screen);
            return Err(format!("the picture has no place, {why:?}"));
        }
    };
    let through = Through(RefCell::new(engine), newer);
    match plan.start(&through, Some(place)) {
        Ok(shown) => Ok((shown, screen)),
        Err(why) => {
            // While the output may still read it, the memory has to stay.
            if present::visible(&through, source, false).is_ok() {
                through.0.into_inner().remove_screen(screen);
            } else {
                core::mem::forget(screen);
            }
            Err(why)
        }
    }
}

impl Output {
    /// Runs on the control thread, like all of these. A driver with 3D has to have
    /// passed its proof before.
    pub(super) fn start(adapter: &Adapter, source: u32, target: u32, wanted: (u32, u32)) -> Result<Self, String> {
        let (shown, card) = if adapter.full() {
            let made = adapter.engine.with(|e| {
                let newer = Newer::of(adapter, e);
                on_card(e, newer, source, target, wanted)
            });
            let (shown, screen) = made.ok_or("the driver has no 3D")??;
            // The signal may only come after this.
            super::monitors::reports(adapter);
            (shown, Some(RefCell::new(screen)))
        } else {
            (present::Screen::start(adapter, source, target, wanted)?, None)
        };
        Ok(Self { width: shown.width, height: shown.height, shown, card, turns: None })
    }

    /// From now on the output changes its picture only between two of its turns, so nobody
    /// sees half of one. Without room for a second picture all stays as it is.
    pub(super) fn take_turns(&mut self, adapter: &Adapter) {
        let Some(card) = &self.card else { return };
        if !adapter.has_place(Place::SetVidPnSourceAddressWithMultiPlaneOverlay3) {
            return;
        }
        let made = adapter.engine.with(|e| e.take_turns(&mut card.borrow_mut()));
        crate::serial_println!("NT display: two pictures take turns: {:?}", made);
        if let Some(Ok(())) = made {
            self.turns = Some(Cell::new(Turns { step: Step::Ready, number: 1, silent: 0, longest: 0, failed: 0, named: 0, checked: CHECKED }));
        }
    }
    /// A reset of the card takes the picture with it, but the driver goes on. So the output
    /// gets a new picture and the mode once more. True if it did. How often a card may hang
    /// is up to the engine, which is off after that.
    pub(super) fn renew(&mut self, adapter: &Adapter) -> Result<bool, String> {
        let Some(card) = &self.card else { return Ok(false) };
        let lost = |e: &mut Engine<Kernel>| !e.off() && matches!(e.scanout(&card.borrow()), Err(engine::Error::Lost));
        if adapter.engine.with(lost) != Some(true) {
            return Ok(false);
        }
        // Who watches this thread gives it the whole time once more: a card may need seconds.
        adapter.beat.fetch_add(1, Ordering::Relaxed);
        let began = now();
        let (source, target) = self.shown.ends();
        let mut new = Self::start(adapter, source, target, (self.width, self.height))?;
        let same = (new.width, new.height) == (self.width, self.height);
        if self.turns.is_some() {
            new.take_turns(adapter);
        }
        if let (Some(new), Some(old)) = (&new.turns, &self.turns) {
            // The numbers of the pictures only grow.
            let number = old.get().number;
            new.set(Turns { number, checked: number + CHECKED, ..new.get() });
        }
        // The output reads the new picture now.
        if let Some(old) = core::mem::replace(self, new).card {
            adapter.engine.with(|e| e.remove_screen(old.into_inner()));
        }
        crate::serial_println!("NT display: the card was reset, the desktop has a new picture on it after {} ms", now() - began);
        if same { Ok(true) } else { Err("the output has another size after a reset".into()) }
    }

    /// One step of the picture that is on its way. True if the next one may come.
    pub(super) fn step(&self, adapter: &Adapter) -> Result<bool, String> {
        let (Some(turns), Some(card)) = (&self.turns, &self.card) else { return Ok(true) };
        let mut t = turns.get();
        let clock = &adapter.reports.1;
        match t.step {
            Step::Ready => return Ok(true),
            Step::Drawn => {
                adapter.engine.poll();
                let mut screen = card.borrow_mut();
                let mut failed = t.failed;
                let given = adapter.engine.with(|e| {
                    if !e.drawn(&screen) {
                        return Ok(None);
                    }
                    if e.draw_again(&mut screen, failed + 1 >= FAILURES).map_err(|why| format!("the card failed at one picture again and again, {why:?}"))? {
                        failed += 1;
                        return Ok(None);
                    }
                    let place = e.scanout(&screen).map_err(|why| format!("the picture has no place, {why:?}"))?;
                    let through = Through(RefCell::new(e), Newer { timings: false, planes: true });
                    let (began, beats) = (now(), clock.beats());
                    if t.number <= 2 {
                        crate::serial_println!("NT display: picture {} is at {:#x} of segment {:?}", t.number + 1, place.address, place.segment);
                    }
                    self.shown.turn(&through, &primary(place), t.number + 1)?;
                    Ok::<_, String>(Some((began, beats)))
                });
                let Some((began, beats)) = given.ok_or("the driver has no 3D any more")?? else {
                    turns.set(Turns { failed, ..t });
                    return Ok(false);
                };
                screen.turn();
                t.failed = 0;
                t.number += 1;
                t.longest = t.longest.max(now() - began);
                t.step = Step::Given(now(), beats);
            }
            Step::Given(since, beats) => {
                let seen = clock.shown() == t.number;
                // Other kinds of reports have no number. Then it is seen after the second turn.
                let passed = clock.shown() == 0 && clock.beats().wrapping_sub(beats) >= 2;
                if !seen && !passed && now() - since < TURN_MS {
                    return Ok(false);
                }
                t.silent += u64::from(!seen && !passed);
                t.named += u64::from(seen);
                t.step = Step::Ready;
                if t.number == t.checked || cfg!(feature = "display-real-card-test") && t.number % TOLD == 0 {
                    let began = now();
                    let wrong = adapter.engine.with(|e| e.wrong_points(&mut card.borrow_mut()));
                    crate::serial_println!(
                        "NT display: picture {} for the monitor has {:?} wrong points and points unlike the first, of {}, read in {} ms",
                        t.number, wrong, self.width * self.height, now() - began
                    );
                }
                if t.number == 2 || t.number % TOLD == 0 {
                    crate::serial_println!(
                        "NT display: {} pictures took turns, {} without a report, {} reported by number, longest call {} ms",
                        t.number - 1, t.silent, t.named, t.longest
                    );
                    t.longest = 0;
                }
            }
        }
        turns.set(t);
        Ok(matches!(t.step, Step::Ready))
    }

    /// Show the changed parts of a picture of the size of the output.
    pub(super) fn show(&self, adapter: &Adapter, picture: &Picture, changed: &[Rect]) -> Result<(), String> {
        let Some(card) = &self.card else { return self.shown.show(adapter, picture, changed) };
        self.shown.check(picture, changed)?;
        let points = &picture.points[..self.width as usize * self.height as usize];
        let mut screen = card.borrow_mut();
        let done = adapter.engine.with(|e| {
            // The last changes may still be on their way.
            e.finish_screen(&screen)?;
            e.draw_screen(&mut screen, points, changed)
        });
        match done {
            None => Err("the driver has no 3D any more".into()),
            Some(Err(why)) => Err(format!("the card did not draw, {why:?}")),
            Some(Ok(_)) => {
                if let Some(turns) = &self.turns {
                    turns.set(Turns { step: Step::Drawn, ..turns.get() });
                }
                Ok(())
            }
        }
    }

    /// What the output shows, read back from the card. None without 3D.
    pub(super) fn read(&self, adapter: &Adapter, points: &mut [u32]) -> Option<Result<(), engine::Error>> {
        let mut screen = self.card.as_ref()?.borrow_mut();
        adapter.engine.with(|e| e.read_screen(&mut screen, points))
    }

    /// Darken the output before the driver stops. `signal`: the monitor keeps its signal.
    /// What comes back belongs to that mode and stays until the driver has stopped.
    pub(super) fn end(self, adapter: &Adapter, signal: bool) -> present::Screen {
        let Some(card) = self.card else {
            let _ = if signal { self.shown.blank(adapter) } else { self.shown.hide(adapter) };
            return self.shown;
        };
        let shown = self.shown;
        // Only the signal ends here.
        let newer = Newer { timings: adapter.has_place(Place::SetTimingsFromVidPn), planes: false };
        adapter.engine.with(|e| {
            let through = Through(RefCell::new(e), newer);
            let dark = if signal { shown.blank(&through) } else { shown.hide(&through) }.is_ok();
            if dark { through.0.into_inner().remove_screen(card.into_inner()) } else { core::mem::forget(card) }
        });
        shown
    }
}
