// SPDX-License-Identifier: MIT
//! The picture that an output shows from memory of the card. Its layout is a
//! secret of the driver, so points go into a second picture with known rows, and
//! the driver itself writes the commands that copy the changed parts over.
//!
//! It has a program of its own. After a reset that one is lost like all others:
//! remove the screen and add a new one. Layouts from Microsoft's documentation of
//! d3dkmddi.h and d3dkmdt.h, for x64.
use super::{
    super::{
        abi_full::Place as Function,
        memory::{self, abi::SegmentId, PAGE},
        schedule::abi::*,
    },
    windows::Shown, Engine, Error, Ground, Outcome, Pages, Result, CONFLICT, INVALID, MOST_PRIVATE, NO_SPACE,
};
use alloc::{vec, vec::Vec};

/// D3DDDIFMT_X8R8G8B8: blue, green, red, unused
const FORMAT: u32 = 22;
const POINT: usize = 4;
const LONGEST_SIDE: u32 = 16384;
/// D3DKMDT_STANDARDALLOCATION_TYPE
const PRIMARY: u32 = 1;
const SHADOW: u32 = 2;
/// Blt in DXGK_PRESENTFLAGS
const COPY: u32 = 1;
/// STATUS_GRAPHICS_INSUFFICIENT_DMA_BUFFER
const FULL: u32 = 0xc01e_0001;
/// For drivers that name no size for their commands, and the most they get
const COMMANDS: u32 = 64 << 10;
const MOST_COMMANDS: u32 = 1 << 20;
/// D3DDDI_PATCHLOCATIONLIST: allocation, slot, driver, offset there, offset in the
/// commands, offset of the split
type Patch = [u32; 6];
// With DXGKARG_PRESENT and its list, as the documentation has them for x64
const _: () = assert!(size_of::<Patch>() == 24 && size_of::<Present>() == 168 && size_of::<Listed>() == 32);
/// How many of them a driver gets at most
const MOST_PATCHES: u32 = 4096;
/// More than any driver should need for one picture
const MOST_PARTS: usize = 4096;

/// D3DKMDT_SHAREDPRIMARYSURFACEDATA
#[repr(C)]
struct Primary {
    width: u32,
    height: u32,
    format: u32,
    refresh: (u32, u32),
    source: u32,
}
/// D3DKMDT_SHADOWSURFACEDATA
#[repr(C)]
struct Shadow {
    width: u32,
    height: u32,
    format: u32,
    pitch: u32,
}
/// DXGKARG_GETSTANDARDALLOCATIONDRIVERDATA
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Standard {
    kind: u32,
    data: u64,
    private: u64,
    private_bytes: u32,
    common: u64,
    common_bytes: u32,
    adapter: u32,
}
/// DXGK_PRESENTALLOCATIONINFO, which contexts with virtual addresses get in place
/// of DXGK_ALLOCATIONLIST
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Listed {
    opened: u64,
    address: u64,
    /// Where it is in its segment, as DXGKARG_SETVIDPNSOURCEADDRESS counts. AMD's driver
    /// takes that for something of its own and crashes, so it gets 0.
    physical: u64,
    segment: u16,
    adapter: u16,
}
/// DXGKARG_PRESENT
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Present {
    buffer: u64,
    bytes: u32,
    private: u64,
    private_bytes: u32,
    list: u64,
    patches: u64,
    patch_count: u32,
    progress: u32,
    color: u32,
    to: Rect,
    from: Rect,
    count: u32,
    parts: u64,
    interval: u32,
    flags: u32,
    segment: u32,
    physical: u64,
    reserved: u32,
    address: u64,
    sources: u32,
    targets: u32,
    extra_bytes: u32,
    extra: u64,
}

/// Left, top, right and bottom, the last two outside
pub type Rect = [i32; 4];

#[derive(Clone, Copy)]
pub struct Mode {
    pub width: u32,
    pub height: u32,
    /// Pictures in a second, as a fraction
    pub refresh: (u32, u32),
    /// The source of the network that shows it
    pub source: u32,
    /// The part of the card that copies
    pub node: u32,
}

/// What an output needs to know to show it
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Scanout {
    /// The driver's name, as in DXGKARG_COMMITVIDPN and DXGKARG_SETVIDPNSOURCEADDRESS
    pub allocation: u64,
    /// As the driver counts, and the address there
    pub segment: SegmentId,
    pub address: u64,
    /// The driver's name of the context that draws the picture
    pub context: u64,
}

/// A picture with known rows that the processor sees
pub(super) struct Linear {
    pub(super) id: u32,
    /// Where the card sees it
    at: u64,
    pitch: u32,
    /// Where the processor sees it, if it is on the card
    window: Option<(u64, u64)>,
    shown: Option<Shown>,
}

impl Linear {
    pub(super) fn place(&self) -> (u32, u64) {
        (self.id, self.at)
    }
}

pub struct Screen<P> {
    pub(super) program: u32,
    context: u32,
    pub(super) mode: Mode,
    /// The card draws here. With `second` this is the one that is not seen.
    pub(super) primary: (u32, u64),
    /// The output shows this one meanwhile.
    second: Option<(u32, u64)>,
    /// What `primary` has not got yet from the picture before
    behind: Vec<Rect>,
    pub(super) shadow: Linear,
    commands: P,
    commands_at: u64,
    commands_bytes: u32,
    pub(super) job: Option<u64>,
}

impl<P> Screen<P> {
    pub fn mode(&self) -> Mode {
        self.mode
    }
    /// The output has got the picture of `scanout`.
    pub fn turn(&mut self) {
        if let Some(second) = &mut self.second {
            core::mem::swap(&mut self.primary, second);
        }
    }
}

impl<G: Ground> Engine<G> {
    /// Both pictures are black at first.
    pub fn add_screen(&mut self, mode: Mode) -> Result<Screen<G::Pages>> {
        let side = 1..=LONGEST_SIDE;
        if !side.contains(&mode.width) || !side.contains(&mode.height) {
            return Err(INVALID);
        }
        let program = self.add_program()?;
        // This takes everything along that was made until then.
        self.make_screen(program, mode).inspect_err(|_| self.remove_program(program))
    }

    fn make_screen(&mut self, program: u32, mode: Mode) -> Result<Screen<G::Pages>> {
        let Mode { width, height, refresh, source, node } = mode;
        let context = self.new_context(program, node, CONTEXT_VIRTUAL | CONTEXT_GDI, &[])?;
        let wants = self.program(program)?.contexts.get(&context).ok_or(INVALID)?.wants;
        let mut data = Primary { width, height, format: FORMAT, refresh, source };
        let primary = self.standard(program, PRIMARY, &raw mut data as u64)?;
        if let Some(a) = self.books.allocations.get_mut(&primary) {
            // An output has no page tables.
            a.physical = true;
        }
        let primary = (primary, self.bring_picture(program, primary)?);
        let bytes = if wants.buffer_bytes == 0 { COMMANDS } else { wants.buffer_bytes };
        if bytes > MOST_COMMANDS || wants.private_bytes as usize > MOST_PRIVATE {
            return Err(INVALID);
        }
        let (commands, commands_at) = self.lend_pages(program, bytes.into(), |_| {})?;
        match self.add_linear(program, (width, height)) {
            Ok(shadow) => Ok(Screen {
                program, context, mode, primary, second: None, behind: Vec::new(), shadow, commands, commands_at, commands_bytes: bytes, job: None,
            }),
            Err(why) => {
                self.take_pages(program, commands, commands_at, bytes.into());
                Err(why)
            }
        }
    }

    /// From now on nobody sees how the card draws: it draws into another picture than the
    /// output shows. `turn` after every picture that the output has got.
    pub fn take_turns(&mut self, screen: &mut Screen<G::Pages>) -> Result<()> {
        self.program(screen.program)?;
        let Mode { width, height, refresh, source, .. } = screen.mode;
        let mut data = Primary { width, height, format: FORMAT, refresh, source };
        let id = self.standard(screen.program, PRIMARY, &raw mut data as u64)?;
        if let Some(a) = self.books.allocations.get_mut(&id) {
            a.physical = true;
        }
        let at = self.bring_picture(screen.program, id)?;
        screen.second = Some(core::mem::replace(&mut screen.primary, (id, at)));
        screen.behind = vec![[0, 0, width as i32, height as i32]];
        Ok(())
    }
    /// The card has done all that `draw_screen` gave it.
    pub fn drawn(&self, screen: &Screen<G::Pages>) -> bool {
        !screen.job.is_some_and(|job| self.jobs.contains_key(&job))
    }

    /// The card has failed at the last picture, so nobody may see it: it draws all of it once
    /// more. True if it does. `drawn` has to hold. `last`: it gives up instead.
    pub fn draw_again(&mut self, screen: &mut Screen<G::Pages>, last: bool) -> Result<bool> {
        self.program(screen.program)?;
        if self.books.programs.get_mut(&screen.program).and_then(|p| p.trouble.take()).is_none() {
            return Ok(false);
        }
        if last {
            return Err(Error::Lost);
        }
        screen.behind = vec![[0, 0, screen.mode.width as i32, screen.mode.height as i32]];
        let parts = screen.behind.clone();
        // `behind` stays whole, because the picture after this one needs it as well.
        self.copy_over(screen, screen.shadow.place(), screen.primary, &parts)?;
        Ok(true)
    }

    fn bring_picture(&mut self, program: u32, id: u32) -> Result<u64> {
        self.want(program, id)?;
        // An output reads it all the time, or the processor does, so it must never move.
        self.memory.hold(id)?;
        let bytes = self.memory.size(id).ok_or(INVALID)?;
        self.map(program, id, 0, bytes, 0, true)
    }

    pub(super) fn add_linear(&mut self, program: u32, (width, height): (u32, u32)) -> Result<Linear> {
        let mut data = Shadow { width, height, format: FORMAT, pitch: 0 };
        let id = self.standard(program, SHADOW, &raw mut data as u64)?;
        let made = self.make_linear(program, id, data.pitch, (width, height));
        made.inspect_err(|_| self.drop_allocation(id))
    }
    fn make_linear(&mut self, program: u32, id: u32, pitch: u32, (width, height): (u32, u32)) -> Result<Linear> {
        let bytes = self.memory.size(id).ok_or(INVALID)?;
        if (pitch as usize) < width as usize * POINT || u64::from(pitch) * u64::from(height) > bytes {
            return Err(INVALID);
        }
        let at = self.bring_picture(program, id)?;
        let place = self.memory.place(id).ok_or(INVALID)?;
        let segment = &self.books.card.segments[place.segment as usize];
        if segment.aperture() {
            return Ok(Linear { id, at, pitch, window: None, shown: None });
        }
        if !segment.seen_by_processor() && segment.window().is_none() {
            return Err(CONFLICT);
        }
        let (card, handle) = (&self.books.card, self.books.allocations[&id].handle);
        let mut windows = self.windows.borrow_mut();
        let shown = windows.open(&self.ground, self.adapter, card, handle, (place.segment, place.offset, bytes))?;
        let Some(window) = self.ground.map(shown.physical, bytes) else {
            windows.close(&self.ground, self.adapter, card, &shown);
            return Err(NO_SPACE);
        };
        Ok(Linear { id, at, pitch, window: Some((window, bytes)), shown: Some(shown) })
    }
    pub(super) fn close_window(&self, picture: &Linear) {
        if let Some((window, bytes)) = picture.window {
            self.ground.unmap(window, bytes);
        }
        if let Some(shown) = &picture.shown {
            self.close_shown(shown);
        }
    }

    /// Lets the driver describe a picture of this kind, and makes it.
    fn standard(&mut self, program: u32, kind: u32, data: u64) -> Result<u32> {
        let mut ask = Standard { kind, data, ..Default::default() };
        self.open_call(Function::GetStandardAllocationDriverData, self.adapter, &raw mut ask as u64)?;
        let (private_bytes, common_bytes) = (ask.private_bytes, ask.common_bytes);
        if private_bytes.max(common_bytes) as usize > MOST_PRIVATE {
            return Err(INVALID);
        }
        let (mut private, mut common) = (vec![0u8; private_bytes as usize], vec![0u8; common_bytes as usize]);
        let mut ask = Standard {
            kind, data, private: list_mut(&mut private), private_bytes, common: list_mut(&mut common), common_bytes, adapter: 0,
        };
        self.open_call(Function::GetStandardAllocationDriverData, self.adapter, &raw mut ask as u64)?;
        self.add_allocations(program, vec![private], common, true)?.pop().map(|(id, _)| id).ok_or(INVALID)
    }

    pub fn scanout(&self, screen: &Screen<G::Pages>) -> Result<Scanout> {
        let contexts = &self.program(screen.program)?.contexts;
        let context = contexts.get(&screen.context).ok_or(INVALID)?.handle;
        let id = screen.primary.0;
        let place = self.memory.place(id).ok_or(INVALID)?;
        let base = self.books.card.segments[place.segment as usize].base;
        Ok(Scanout {
            allocation: self.books.allocations.get(&id).ok_or(INVALID)?.handle,
            segment: SegmentId::card(place.segment).ok_or(INVALID)?,
            address: base.checked_add(place.offset).ok_or(INVALID)?,
            context,
        })
    }

    /// Takes changed parts of a picture of the size of the screen, one row after the
    /// other without gaps. False: the last ones are still on their way, so nothing
    /// was taken, and the caller has to come back with them.
    pub fn draw_screen(&mut self, screen: &mut Screen<G::Pages>, points: &[u32], changed: &[Rect]) -> Result<bool> {
        self.program(screen.program)?;
        let Mode { width, height, .. } = screen.mode;
        let inside = |r: &Rect| {
            0 <= r[0] && r[0] < r[2] && r[2] as u32 <= width && 0 <= r[1] && r[1] < r[3] && r[3] as u32 <= height
        };
        if points.len() != width as usize * height as usize || !changed.iter().all(inside) {
            return Err(INVALID);
        }
        if screen.job.is_some_and(|job| self.jobs.contains_key(&job)) {
            return Ok(false);
        }
        if changed.is_empty() {
            return Ok(true);
        }
        for r in changed {
            let (left, right) = (r[0] as usize, r[2] as usize);
            for y in r[1] as usize..r[3] as usize {
                let start = y * width as usize;
                self.write(&screen.shadow, (left, y), &points[start + left..start + right])?;
            }
        }
        let mut parts = changed.to_vec();
        if screen.second.is_some() {
            parts.append(&mut screen.behind);
        }
        if let Err(why) = self.copy_over(screen, screen.shadow.place(), screen.primary, &parts) {
            screen.behind = parts;
            return Err(why);
        }
        if screen.second.is_some() {
            screen.behind = changed.to_vec();
        }
        Ok(true)
    }

    pub(super) fn write(&self, picture: &Linear, place: (usize, usize), points: &[u32]) -> Result<()> {
        let from = points.as_ptr() as *const u8;
        self.pieces(picture, place, size_of_val(points), |at, done, count| unsafe {
            core::ptr::copy_nonoverlapping(from.add(done), at as *mut u8, count)
        })
    }
    pub(super) fn read(&self, picture: &Linear, place: (usize, usize), points: &mut [u32]) -> Result<()> {
        let to = points.as_mut_ptr() as *mut u8;
        self.pieces(picture, place, size_of_val(points), |at, done, count| unsafe {
            core::ptr::copy_nonoverlapping(at as *const u8, to.add(done), count)
        })
    }
    /// Where the processor finds a part of a row: address, how much came before, bytes
    fn pieces(
        &self, picture: &Linear, (x, y): (usize, usize), bytes: usize, mut each: impl FnMut(usize, usize, usize),
    ) -> Result<()> {
        let at = y * picture.pitch as usize + x * POINT;
        if let Some((window, size)) = picture.window {
            if at as u64 + bytes as u64 > size {
                return Err(INVALID);
            }
            each(window as usize + at, 0, bytes);
            return Ok(());
        }
        let pages = self.pages(picture.id).ok_or(INVALID)?;
        let mut done = 0;
        while done < bytes {
            let (page, offset) = ((at + done) / PAGE as usize, (at + done) % PAGE as usize);
            let count = (PAGE as usize - offset).min(bytes - done);
            each(pages.get(page).ok_or(INVALID)?.address() as usize + offset, done, count);
            done += count;
        }
        Ok(())
    }

    /// DxgkDdiPresent, once for each buffer that the driver fills
    pub(super) fn copy_over(
        &mut self, screen: &mut Screen<G::Pages>, from: (u32, u64), to: (u32, u64), changed: &[Rect],
    ) -> Result<()> {
        let context = *self.program(screen.program)?.contexts.get(&screen.context).ok_or(INVALID)?;
        let opened = |id: u32| self.books.allocations.get(&id).map_or(0, |a| a.opened);
        let listed = |(id, address): (u32, u64)| -> Result<Listed> {
            let place = self.memory.place(id).ok_or(INVALID)?;
            let base = self.books.card.segments.get(place.segment as usize).ok_or(INVALID)?.base;
            Ok(Listed {
                opened: opened(id),
                address,
                physical: if self.ground.virtual_lists() { 0 } else { base.checked_add(place.offset).ok_or(INVALID)? },
                segment: u16::try_from(place.segment + 1).map_err(|_| INVALID)?,
                adapter: 0,
            })
        };
        // The source is the second, and the target the third. Both stay in place.
        let all = [Listed::default(), listed(from)?, listed(to)?];
        // With addresses in the list nothing is left to patch. But nobody says that a
        // driver writes no such notes, so it gets room for them, and nobody reads them.
        let mut patches = vec![Patch::default(); context.wants.patches.clamp(16, MOST_PATCHES) as usize];
        let mut progress = 0;
        for _ in 0..MOST_PARTS {
            let listed = all;
            let whole = [0, 0, screen.mode.width as i32, screen.mode.height as i32];
            let mut private = vec![0u8; context.wants.private_bytes as usize];
            let start = screen.commands.address();
            let mut present = Present {
                buffer: start,
                bytes: screen.commands_bytes,
                private: list_mut(&mut private),
                private_bytes: private.len() as u32,
                list: list(&listed),
                patches: patches.as_mut_ptr() as u64,
                patch_count: patches.len() as u32,
                progress,
                to: whole,
                from: whole,
                count: changed.len() as u32,
                parts: list(changed),
                flags: COPY,
                physical: screen.commands.physical(),
                address: screen.commands_at,
                sources: 1,
                targets: 1,
                ..Default::default()
            };
            let status = self.ground.call(Function::Present, context.handle, &raw mut present as u64);
            if status != FULL && status as i32 != 0 {
                return Err(Error::Driver(status));
            }
            let used = present.buffer.checked_sub(start).filter(|n| *n <= screen.commands_bytes.into()).ok_or(INVALID)?;
            // It has to get on, or it never ends.
            if status == FULL && (used == 0 || present.progress == progress) {
                return Err(INVALID);
            }
            if used != 0 {
                let at = (screen.commands_at, used as u32);
                let job = self.start_work(screen.program, screen.context, at, private, 0)?;
                screen.job = Some(job);
                if status == FULL {
                    self.wait_for(job)?;
                    screen.job = None;
                }
            }
            if status != FULL {
                return Ok(());
            }
            progress = present.progress;
        }
        Err(INVALID)
    }

    /// Others go on meanwhile, and whoever polls still finds out what has ended.
    pub(super) fn wait_for(&mut self, job: u64) -> Result<()> {
        let mut others = Vec::new();
        let mut result = None;
        while result.is_none() {
            for (name, outcome) in self.poll() {
                if name == job { result = Some(outcome) } else { others.push((name, outcome)) }
            }
            if result.is_none() {
                self.ground.rest();
            }
        }
        others.append(&mut self.ended);
        self.ended = others;
        match result {
            Some(Outcome::Done) => Ok(()),
            Some(Outcome::Failed(status)) => Err(Error::Driver(status)),
            Some(Outcome::Lost) => Err(Error::Lost),
            _ => Err(INVALID),
        }
    }

    /// Only when no output shows it any more
    pub fn remove_screen(&mut self, screen: Screen<G::Pages>) {
        self.quiet(screen.program);
        self.close_window(&screen.shadow);
        self.remove_context(screen.program, screen.context);
        self.take_pages(screen.program, screen.commands, screen.commands_at, screen.commands_bytes.into());
        self.remove_program(screen.program);
    }

    /// Memory of the computer that the program's work can use. `fill` gets it before
    /// the card sees it.
    pub(super) fn lend_pages(
        &mut self, program: u32, bytes: u64, fill: impl FnOnce(&G::Pages),
    ) -> Result<(G::Pages, u64)> {
        use memory::space::{Range, What};
        self.program(program)?;
        let bytes = memory::up(bytes, PAGE).ok_or(INVALID)?;
        let pages = self.ground.pages(bytes).ok_or(NO_SPACE)?;
        fill(&pages);
        let what = What::Computer { address: pages.physical() };
        let p = self.books.programs.get_mut(&program).ok_or(INVALID)?;
        let at = p.space.find(bytes, PAGE, 0, 0)?;
        p.space.reserve(at, bytes)?;
        if let Err(why) = p.space.set(at, bytes, what, 0) {
            p.space.free(at, bytes)?;
            return Err(why.into());
        }
        if let Err(why) = self.show_range(program, Range { start: at, size: bytes, what }) {
            // Without tables the address was given back, and the card never saw it.
            if self.books.programs.get(&program).is_some_and(|p| p.space.at(at).is_some()) {
                self.take_pages(program, pages, at, bytes);
            }
            return Err(why);
        }
        Ok((pages, at))
    }
    pub(super) fn take_pages(&mut self, program: u32, pages: G::Pages, at: u64, bytes: u64) {
        self.quiet(program);
        let gone = memory::up(bytes, PAGE).ok_or(INVALID).and_then(|bytes| self.take_back(program, at, bytes));
        if !self.unseen(&gone) {
            // The card may still use them.
            core::mem::forget(pages);
        }
    }
}
