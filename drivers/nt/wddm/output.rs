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
    present::{self, Driver, Picture, Plan, Primary, Rect},
};
use super::super::memory::Run;
use alloc::{format, string::String};
use core::cell::RefCell;

pub(super) struct Output {
    pub(super) width: u32,
    pub(super) height: u32,
    shown: present::Screen,
    /// With 3D only
    card: Option<RefCell<engine::Screen<Run>>>,
}

/// The driver may ask for more in these calls, so they go through the engine.
struct Through<'a>(RefCell<&'a mut Engine<Kernel>>);
impl Driver for Through<'_> {
    unsafe fn call(&self, function: usize, argument: *mut u64) -> Option<u32> {
        let place = match function {
            ddi::VIDPN_SUPPORTED => Place::IsSupportedVidPn,
            ddi::VIDPN_MODALITY => Place::EnumVidPnCofuncModality,
            ddi::VIDPN_VISIBILITY => Place::SetVidPnSourceVisibility,
            ddi::VIDPN_COMMIT => Place::CommitVidPn,
            present::ddi::ADDRESS => Place::SetVidPnSourceAddress,
            _ => return None,
        };
        let status = self.0.borrow_mut().ask_mode(place, argument as u64);
        // Only the answer to the first question is in the second word.
        let yes = if function == ddi::VIDPN_SUPPORTED { *argument.add(1) as u8 } else { 1 };
        crate::serial_println!("NT display: mode, step {} answers {:#x}, yes {}", function, status, yes);
        Some(status)
    }
}

/// Everything that can fail without a change to the output comes first.
fn on_card(
    engine: &mut Engine<Kernel>, source: u32, target: u32, wanted: (u32, u32),
) -> Result<(present::Screen, engine::Screen<Run>), String> {
    let plan = Plan::new(&Through(RefCell::new(engine)), source, target, wanted)?;
    let mode = engine::Mode { width: plan.width, height: plan.height, refresh: plan.refresh, source, node: 0 };
    let screen = engine.add_screen(mode).map_err(|why| format!("no memory for the picture, {why:?}"))?;
    let place = match engine.scanout(&screen) {
        Ok(p) => Primary { allocation: p.allocation, segment: p.segment.number(), address: p.address },
        Err(why) => {
            engine.remove_screen(screen);
            return Err(format!("the picture has no place, {why:?}"));
        }
    };
    let through = Through(RefCell::new(engine));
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
            let made = adapter.engine.with(|e| on_card(e, source, target, wanted));
            let (shown, screen) = made.ok_or("the driver has no 3D")??;
            (shown, Some(RefCell::new(screen)))
        } else {
            (present::Screen::start(adapter, source, target, wanted)?, None)
        };
        Ok(Self { width: shown.width, height: shown.height, shown, card })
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
            Some(Ok(_)) => Ok(()),
        }
    }

    /// What the output shows, read back from the card. None without 3D.
    pub(super) fn read(&self, adapter: &Adapter, points: &mut [u32]) -> Option<Result<(), engine::Error>> {
        let mut screen = self.card.as_ref()?.borrow_mut();
        adapter.engine.with(|e| e.read_screen(&mut screen, points))
    }

    /// Darken the output before the driver stops.
    pub(super) fn end(self, adapter: &Adapter) {
        let Some(card) = self.card else {
            let _ = self.shown.hide(adapter);
            return;
        };
        let shown = self.shown;
        adapter.engine.with(|e| {
            let dark = shown.hide(&Through(RefCell::new(e))).is_ok();
            if dark { e.remove_screen(card.into_inner()) } else { core::mem::forget(card) }
        });
    }
}
