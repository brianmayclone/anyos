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
    Engine, Error, Ground, Outcome, Pages, Result, CONFLICT, INVALID, MOST_PRIVATE, NO_SPACE,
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
const _: () = assert!(size_of::<Patch>() == 24 && size_of::<Present>() == 168 && size_of::<Listed>() == 24);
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
/// DXGK_ALLOCATIONLIST
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Listed {
    opened: u64,
    /// Bit 0: it is written. Then the segment.
    flags: u32,
    address: u64,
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
}

pub struct Screen<P> {
    program: u32,
    context: u32,
    mode: Mode,
    primary: (u32, u64),
    shadow: (u32, u64),
    pitch: u32,
    /// Where the processor sees the second picture, if it is on the card
    window: Option<(u64, u64)>,
    commands: P,
    commands_at: u64,
    commands_bytes: u32,
    job: Option<u64>,
}

impl<P> Screen<P> {
    pub fn mode(&self) -> Mode {
        self.mode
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
        let mut data = Shadow { width, height, format: FORMAT, pitch: 0 };
        let shadow = self.standard(program, SHADOW, &raw mut data as u64)?;
        let pitch = data.pitch;
        let row = width as usize * POINT;
        if (pitch as usize) < row || u64::from(pitch) * u64::from(height) > self.memory.size(shadow).unwrap_or(0) {
            return Err(INVALID);
        }
        let mut seen = [0; 2];
        for (at, id) in seen.iter_mut().zip([primary, shadow]) {
            self.want(program, id)?;
            // An output reads it all the time, so it must never move.
            self.memory.hold(id)?;
            let bytes = self.memory.size(id).ok_or(INVALID)?;
            *at = self.map(program, id, 0, bytes, 0, true)?;
        }
        let bytes = if wants.buffer_bytes == 0 { COMMANDS } else { wants.buffer_bytes };
        if bytes > MOST_COMMANDS || wants.private_bytes as usize > MOST_PRIVATE {
            return Err(INVALID);
        }
        let (commands, commands_at) = self.lend_pages(program, bytes.into(), |_| {})?;
        let mut screen = Screen {
            program, context, mode, primary: (primary, seen[0]), shadow: (shadow, seen[1]), pitch, window: None,
            commands, commands_at, commands_bytes: bytes, job: None,
        };
        if let Err(why) = self.look_at(&mut screen) {
            self.take_pages(program, screen.commands, commands_at, bytes.into());
            return Err(why);
        }
        Ok(screen)
    }

    fn look_at(&mut self, screen: &mut Screen<G::Pages>) -> Result<()> {
        let place = self.memory.place(screen.shadow.0).ok_or(INVALID)?;
        let segment = &self.books.card.segments[place.segment as usize];
        if segment.aperture() {
            return Ok(());
        }
        if !segment.seen_by_processor() {
            return Err(CONFLICT);
        }
        let bytes = self.memory.size(screen.shadow.0).ok_or(INVALID)?;
        let physical = segment.cpu.checked_add(place.offset).ok_or(INVALID)?;
        screen.window = Some((self.ground.map(physical, bytes).ok_or(NO_SPACE)?, bytes));
        Ok(())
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
        let at = |v: &mut Vec<u8>| if v.is_empty() { 0 } else { v.as_mut_ptr() as u64 };
        let mut ask = Standard {
            kind, data, private: at(&mut private), private_bytes, common: at(&mut common), common_bytes, adapter: 0,
        };
        self.open_call(Function::GetStandardAllocationDriverData, self.adapter, &raw mut ask as u64)?;
        self.add_allocations(program, vec![private], common, true)?.pop().map(|(id, _)| id).ok_or(INVALID)
    }

    pub fn scanout(&self, screen: &Screen<G::Pages>) -> Result<Scanout> {
        self.program(screen.program)?;
        let id = screen.primary.0;
        let place = self.memory.place(id).ok_or(INVALID)?;
        let base = self.books.card.segments[place.segment as usize].base;
        Ok(Scanout {
            allocation: self.books.allocations.get(&id).ok_or(INVALID)?.handle,
            segment: SegmentId::card(place.segment).ok_or(INVALID)?,
            address: base.checked_add(place.offset).ok_or(INVALID)?,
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
                self.write(screen, y * screen.pitch as usize + left * POINT, &points[start + left..start + right])?;
            }
        }
        self.copy_over(screen, changed)?;
        Ok(true)
    }

    fn write(&self, screen: &Screen<G::Pages>, at: usize, points: &[u32]) -> Result<()> {
        let bytes = size_of_val(points);
        let from = points.as_ptr() as *const u8;
        if let Some((window, size)) = screen.window {
            if at as u64 + bytes as u64 > size {
                return Err(INVALID);
            }
            unsafe { core::ptr::copy_nonoverlapping(from, (window as usize + at) as *mut u8, bytes) };
            return Ok(());
        }
        let pages = self.pages(screen.shadow.0).ok_or(INVALID)?;
        let mut done = 0;
        while done < bytes {
            let (page, offset) = ((at + done) / PAGE as usize, (at + done) % PAGE as usize);
            let count = (PAGE as usize - offset).min(bytes - done);
            let to = pages.get(page).ok_or(INVALID)?.address() as usize + offset;
            unsafe { core::ptr::copy_nonoverlapping(from.add(done), to as *mut u8, count) };
            done += count;
        }
        Ok(())
    }

    /// DxgkDdiPresent, once for each buffer that the driver fills
    fn copy_over(&mut self, screen: &mut Screen<G::Pages>, changed: &[Rect]) -> Result<()> {
        let context = *self.program(screen.program)?.contexts.get(&screen.context).ok_or(INVALID)?;
        let opened = |id: u32| self.books.allocations.get(&id).map_or(0, |a| a.opened);
        let segment = |id: u32| self.memory.place(id).map_or(0, |p| p.segment + 1);
        let listed = |(id, address): (u32, u64), write: bool| Listed {
            opened: opened(id),
            flags: u32::from(write) | segment(id) << 1,
            address,
        };
        // The source is the second, and the target the third. Both stay in place.
        let all = [Listed::default(), listed(screen.shadow, false), listed(screen.primary, true)];
        // With addresses in the list nothing is left to patch. But nobody says that a
        // driver writes no such notes, so it gets room for them, and nobody reads them.
        let mut patches = vec![Patch::default(); context.wants.patches.clamp(16, MOST_PATCHES) as usize];
        let mut progress = 0;
        for _ in 0..MOST_PARTS {
            let list = all;
            let whole = [0, 0, screen.mode.width as i32, screen.mode.height as i32];
            let mut private = vec![0u8; context.wants.private_bytes as usize];
            let start = screen.commands.address();
            let mut present = Present {
                buffer: start,
                bytes: screen.commands_bytes,
                private: private.as_mut_ptr() as u64,
                private_bytes: private.len() as u32,
                list: list.as_ptr() as u64,
                patches: patches.as_mut_ptr() as u64,
                patch_count: patches.len() as u32,
                progress,
                to: whole,
                from: whole,
                count: changed.len() as u32,
                parts: changed.as_ptr() as u64,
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
    fn wait_for(&mut self, job: u64) -> Result<()> {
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
        if let Some((window, bytes)) = screen.window {
            self.ground.unmap(window, bytes);
        }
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
