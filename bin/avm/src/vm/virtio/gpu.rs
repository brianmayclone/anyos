//! Graphics card (chapter 5.7). Without 3D the guest draws in its own memory and
//! says which parts to take over. Resources of the card hold the pictures, one
//! of them is on the screen, a small one is the pointer. With 3D, see
//! `acceleration.rs`, a picture can also be in memory of the host.
use super::{queue::Request, Transport, DEVICE};
use alloc::{collections::BTreeMap, vec::Vec};
use core::ops::Range;

mod acceleration;
pub(in crate::vm) mod renderer;

use acceleration::{Acceleration, GET_CAPSET, GET_CAPSET_INFO, OK_CAPSET, OK_CAPSET_INFO, RESOURCE_CREATE_BLOB};

const CONTROL: usize = 0;
const CURSOR: usize = 1;

const GET_DISPLAY_INFO: u32 = 0x100;
const RESOURCE_CREATE_2D: u32 = 0x101;
const RESOURCE_UNREF: u32 = 0x102;
const SET_SCANOUT: u32 = 0x103;
const RESOURCE_FLUSH: u32 = 0x104;
const TRANSFER_TO_HOST_2D: u32 = 0x105;
const ATTACH_BACKING: u32 = 0x106;
const DETACH_BACKING: u32 = 0x107;
const SET_SCANOUT_BLOB: u32 = 0x10d;
const UPDATE_CURSOR: u32 = 0x300;
const MOVE_CURSOR: u32 = 0x301;

const OK: u32 = 0x1100;
const OK_DISPLAY_INFO: u32 = 0x1101;
const ERROR: u32 = 0x1200;
const OUT_OF_MEMORY: u32 = 0x1201;
const WRONG_SCANOUT: u32 = 0x1202;
const WRONG_RESOURCE: u32 = 0x1203;
const WRONG_CONTEXT: u32 = 0x1204;
const WRONG_PARAMETER: u32 = 0x1205;

/// The answer to this request must not overtake its effect.
const FENCE: u32 = 1;
const HEADER: usize = 24;
/// Longest request: a header and the places of a very scattered picture.
const REQUEST_LIMIT: usize = 1 << 20;
const SCREENS: usize = 16;

/// Shared memory for what the guest and the host both see, and its size
pub(in crate::vm) const WINDOW_ID: u8 = 1;
pub(in crate::vm) const WINDOW_BYTES: u64 = 4 << 30;

const DISPLAY_CHANGED: u32 = 1;

pub(in crate::vm) const MAX_WIDTH: u32 = 1920;
pub(in crate::vm) const MAX_HEIGHT: u32 = 1080;
const MAX_SIDE: u32 = 8192;
/// Memory that the guest can take for its pictures.
const MEMORY_LIMIT: usize = 256 << 20;
const RESOURCES: usize = 4096;
const POINTER_SIDE: u32 = 64;

#[derive(Clone, Debug, PartialEq, Eq)]
struct Resource {
    width: u32,
    height: u32,
    /// Positions of red, green, blue in a pixel.
    order: [u8; 3],
    /// Position of the remaining byte. A pointer has its alpha there, even if the
    /// format says that the byte is unused: Linux creates it that way.
    alpha: u8,
    pixels: Vec<u8>,
    backing: Vec<Range<usize>>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Rect {
    x: u32,
    y: u32,
    width: u32,
    height: u32,
}

impl Rect {
    fn inside(&self, width: u32, height: u32) -> bool {
        self.x.checked_add(self.width).is_some_and(|end| end <= width)
            && self.y.checked_add(self.height).is_some_and(|end| end <= height)
    }
}

/// The picture on the screen
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Screen {
    id: u32,
    rect: Rect,
    /// For memory of the host
    layout: Option<Layout>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Layout {
    order: [u8; 3],
    stride: u64,
    offset: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Pointer {
    x: i32,
    y: i32,
    /// Pixels with alpha, 64 in each direction, or none.
    image: Vec<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::vm) struct Gpu {
    pub transport: Transport,
    resources: BTreeMap<u32, Resource>,
    screen: Option<Screen>,
    acceleration: Option<Acceleration>,
    pointer: Pointer,
    /// Size of the window in which the guest is shown.
    pub size: (u32, u32),
    events: u32,
    changed: bool,
}

struct Reader<'a>(&'a [u8]);

impl Reader<'_> {
    fn u32(&mut self) -> Option<u32> {
        let (value, rest) = self.0.split_first_chunk::<4>()?;
        self.0 = rest;
        Some(u32::from_le_bytes(*value))
    }

    fn u64(&mut self) -> Option<u64> {
        Some(self.u32()? as u64 | (self.u32()? as u64) << 32)
    }

    fn rect(&mut self) -> Option<Rect> {
        Some(Rect { x: self.u32()?, y: self.u32()?, width: self.u32()?, height: self.u32()? })
    }
}

impl Gpu {
    pub fn new(width: u32, height: u32) -> Self {
        Self {
            transport: Transport::new(0, 2),
            resources: BTreeMap::new(),
            screen: None,
            acceleration: None,
            pointer: Pointer::default(),
            size: (width.clamp(1, MAX_WIDTH), height.clamp(1, MAX_HEIGHT)),
            events: 0,
            changed: false,
        }
    }

    /// Offer 3D with what the renderer of anyOS can do.
    pub fn accelerate(&mut self, abilities: Vec<u8>) {
        self.transport = Transport::new(acceleration::FEATURES, 2);
        self.acceleration = Some(Acceleration::new(abilities));
    }

    pub fn accelerated(&self) -> bool {
        self.acceleration.is_some()
    }

    /// Where the guest placed the window for memory of the host.
    pub fn place_window(&mut self, at: Option<u64>) {
        if let Some(acceleration) = &mut self.acceleration {
            acceleration.place_window(at);
        }
    }

    /// Work for the thread of `renderer.rs`.
    pub fn take_orders(&mut self) -> Vec<renderer::Job> {
        self.acceleration.as_mut().map_or(Vec::new(), Acceleration::take_orders)
    }

    /// Work that is finished. `ram` must not be empty.
    pub fn finish(&mut self, done: renderer::Done, ram: &mut [u8]) {
        if let Some((request, answer)) = self.acceleration.as_mut().and_then(|a| a.finish(done)) {
            let written = request.answer(ram, &answer);
            self.transport.finish(CONTROL, ram, request.head, written);
        }
    }

    pub fn read(&mut self, offset: u32, width: u8) -> u32 {
        let mut config = [0; 16];
        config[..4].copy_from_slice(&self.events.to_le_bytes());
        config[8] = 1; // Screens
        config[12] = self.acceleration.is_some() as u8; // Kinds of 3D
        self.transport.read(offset, width, &config)
    }

    pub fn write(&mut self, offset: u32, width: u8, value: u64) {
        if offset == DEVICE + 4 {
            self.events &= !(value as u32);
        } else {
            self.transport.write(offset, width, value);
        }
    }

    /// Ask the guest to draw in another size.
    pub fn resize(&mut self, width: u32, height: u32) {
        let size = (width.clamp(1, MAX_WIDTH), height.clamp(1, MAX_HEIGHT));
        if size != self.size {
            self.size = size;
            self.events |= DISPLAY_CHANGED;
            self.transport.config_changed();
        }
    }

    /// Carry out what the guest sent. `ram` is empty as long as the card may
    /// not access memory.
    pub fn tick(&mut self, ram: &mut [u8]) {
        if self.transport.take_restart() {
            self.resources.clear();
            self.screen = None;
            self.pointer = Pointer::default();
            self.events = 0;
            self.changed = true;
            if let Some(acceleration) = &mut self.acceleration {
                acceleration.reset();
            }
        }
        if ram.is_empty() || !self.transport.waiting() {
            return;
        }
        for queue in [CONTROL, CURSOR] {
            // A queue holds at most this many. The rest has to wait, or a
            // guest that never stops would keep the other devices out.
            for _ in 0..super::queue::SIZE {
                if self.acceleration.as_ref().is_some_and(Acceleration::full) {
                    break;
                }
                let Some(request) = self.transport.request(queue, ram) else { break };
                if let Some(written) = self.carry_out(queue, &request, ram) {
                    self.transport.finish(queue, ram, request.head, written);
                }
            }
        }
    }

    /// Returns the length of the answer, or `None` if it comes later.
    fn carry_out(&mut self, queue: usize, request: &Request, ram: &mut [u8]) -> Option<u32> {
        let data = request.data(ram, REQUEST_LIMIT);
        let mut header = [0; HEADER];
        let Some(sent) = data.get(..HEADER) else { return Some(0) };
        let command = u32::from_le_bytes([sent[0], sent[1], sent[2], sent[3]]);
        // A fence returns with its number, context and ring.
        if sent[4] as u32 & FENCE != 0 {
            header[4..].copy_from_slice(&sent[4..]);
        }
        let mut reader = Reader(&data[HEADER..]);
        let mut answer = Vec::new();
        let mut kind = OK;
        let result = match (queue, command) {
            (CURSOR, UPDATE_CURSOR | MOVE_CURSOR) => self.point(command, &mut reader),
            (CONTROL, GET_DISPLAY_INFO) => {
                answer = self.display_info();
                kind = OK_DISPLAY_INFO;
                Ok(())
            }
            (CONTROL, GET_CAPSET_INFO | GET_CAPSET) => {
                kind = if command == GET_CAPSET { OK_CAPSET } else { OK_CAPSET_INFO };
                self.ability(command, &mut reader).map(|ability| answer = ability)
            }
            (CONTROL, RESOURCE_CREATE_BLOB | 0x200..UPDATE_CURSOR) => match &mut self.acceleration {
                Some(acceleration) => {
                    let resources = &self.resources;
                    acceleration.control(command, &data, &header, |id| resources.contains_key(&id), request)?
                }
                None => Err(ERROR),
            },
            (CONTROL, _) => self.control(command, &mut reader, ram),
            _ => Err(ERROR),
        };
        let kind = match result {
            Ok(()) => kind,
            Err(error) => error,
        };
        header[..4].copy_from_slice(&kind.to_le_bytes());
        answer.splice(0..0, header);
        Some(request.answer(ram, &answer))
    }

    fn ability(&self, command: u32, reader: &mut Reader) -> Result<Vec<u8>, u32> {
        let acceleration = self.acceleration.as_ref().ok_or(ERROR)?;
        let which = reader.u32().ok_or(WRONG_PARAMETER)?;
        if command == GET_CAPSET {
            return acceleration.ability(which).map(<[u8]>::to_vec).ok_or(WRONG_PARAMETER);
        }
        Ok(acceleration.ability_info(which).iter().flat_map(|word| word.to_le_bytes()).collect())
    }

    fn display_info(&self) -> Vec<u8> {
        let mut answer = alloc::vec![0; SCREENS * 24];
        for (index, value) in [0, 0, self.size.0, self.size.1, 1].into_iter().enumerate() {
            answer[4 * index..4 * index + 4].copy_from_slice(&value.to_le_bytes());
        }
        answer
    }

    fn control(&mut self, command: u32, reader: &mut Reader, ram: &[u8]) -> Result<(), u32> {
        self.execute(command, reader, ram).unwrap_or(Err(WRONG_PARAMETER))
    }

    /// `None` stands for a request that ends too early.
    fn execute(&mut self, command: u32, reader: &mut Reader, ram: &[u8]) -> Option<Result<(), u32>> {
        Some(match command {
            RESOURCE_CREATE_2D => {
                let (id, format) = (reader.u32()?, reader.u32()?);
                self.create(id, format, reader.u32()?, reader.u32()?)
            }
            RESOURCE_UNREF => {
                let id = reader.u32()?;
                if self.shown(id) {
                    self.screen = None;
                    self.changed = true;
                }
                let freed = self.resources.remove(&id).is_some()
                    || self.acceleration.as_mut().is_some_and(|a| a.free(id));
                freed.then_some(()).ok_or(WRONG_RESOURCE)
            }
            SET_SCANOUT => {
                let rect = reader.rect()?;
                let (screen, id) = (reader.u32()?, reader.u32()?);
                self.show(rect, screen, id)
            }
            SET_SCANOUT_BLOB => {
                let rect = reader.rect()?;
                let (screen, id) = (reader.u32()?, reader.u32()?);
                let size = (reader.u32()?, reader.u32()?);
                let format = reader.u32()?;
                reader.u32()?;
                let stride = reader.u32()?;
                for _ in 1..4 {
                    reader.u32()?;
                }
                let offset = reader.u32()?;
                self.show_blob(rect, screen, id, size, format, stride.into(), offset.into())
            }
            RESOURCE_FLUSH => {
                let rect = reader.rect()?;
                let id = reader.u32()?;
                match self.resources.get(&id) {
                    None if self.blob(id).is_some() => {
                        self.changed |= self.shown(id);
                        Ok(())
                    }
                    None => Err(WRONG_RESOURCE),
                    Some(resource) if !rect.inside(resource.width, resource.height) => Err(WRONG_PARAMETER),
                    Some(_) => {
                        self.changed |= self.shown(id);
                        Ok(())
                    }
                }
            }
            TRANSFER_TO_HOST_2D => {
                let rect = reader.rect()?;
                let offset = reader.u64()?;
                let id = reader.u32()?;
                match self.resources.get_mut(&id) {
                    None => Err(WRONG_RESOURCE),
                    Some(resource) => resource.take(rect, offset, ram).ok_or(WRONG_PARAMETER),
                }
            }
            ATTACH_BACKING => {
                let (id, count) = (reader.u32()?, reader.u32()?);
                // Grows only with what was really sent.
                let mut backing = Vec::new();
                for _ in 0..count {
                    let (address, bytes) = (reader.u64()?, reader.u32()? as u64);
                    reader.u32()?;
                    let end = address.checked_add(bytes)?;
                    if end > ram.len() as u64 {
                        return None;
                    }
                    backing.push(address as usize..end as usize);
                }
                let room = self.used() + size_of_val(&backing[..]) <= MEMORY_LIMIT;
                match self.resources.get_mut(&id) {
                    None => Err(WRONG_RESOURCE),
                    Some(resource) if !resource.backing.is_empty() => Err(ERROR),
                    Some(_) if !room => Err(OUT_OF_MEMORY),
                    Some(resource) => {
                        resource.backing = backing;
                        Ok(())
                    }
                }
            }
            DETACH_BACKING => match self.resources.get_mut(&reader.u32()?) {
                None => Err(WRONG_RESOURCE),
                Some(resource) => {
                    resource.backing = Vec::new();
                    Ok(())
                }
            },
            _ => Err(ERROR),
        })
    }

    fn create(&mut self, id: u32, format: u32, width: u32, height: u32) -> Result<(), u32> {
        let (order, alpha) = bytes_of(format).ok_or(WRONG_PARAMETER)?;
        if id == 0 || self.resources.contains_key(&id) || self.blob(id).is_some() {
            return Err(WRONG_RESOURCE);
        }
        if !(1..=MAX_SIDE).contains(&width) || !(1..=MAX_SIDE).contains(&height) {
            return Err(WRONG_PARAMETER);
        }
        let bytes = width as usize * height as usize * 4;
        let mut pixels = Vec::new();
        if self.resources.len() >= RESOURCES
            || self.used() + bytes > MEMORY_LIMIT
            || pixels.try_reserve_exact(bytes).is_err()
        {
            return Err(OUT_OF_MEMORY);
        }
        pixels.resize(bytes, 0);
        self.resources.insert(id, Resource { width, height, order, alpha, pixels, backing: Vec::new() });
        Ok(())
    }

    fn blob(&self, id: u32) -> Option<&acceleration::Blob> {
        self.acceleration.as_ref()?.blobs.get(&id)
    }

    fn shown(&self, id: u32) -> bool {
        self.screen.is_some_and(|screen| screen.id == id)
    }

    /// Memory that the pictures and the lists of their places take.
    fn used(&self) -> usize {
        self.resources.values().map(|r| r.pixels.len() + size_of_val(&r.backing[..])).sum()
    }

    fn show(&mut self, rect: Rect, screen: u32, id: u32) -> Result<(), u32> {
        if screen != 0 {
            return Err(WRONG_SCANOUT);
        }
        self.changed = true;
        if id == 0 {
            self.screen = None;
            return Ok(());
        }
        let resource = self.resources.get(&id).ok_or(WRONG_RESOURCE)?;
        if !rect.inside(resource.width, resource.height)
            || !(1..=MAX_WIDTH).contains(&rect.width)
            || !(1..=MAX_HEIGHT).contains(&rect.height)
        {
            return Err(WRONG_PARAMETER);
        }
        self.screen = Some(Screen { id, rect, layout: None });
        Ok(())
    }

    /// Show a picture in memory of the host.
    #[allow(clippy::too_many_arguments)]
    fn show_blob(&mut self, rect: Rect, screen: u32, id: u32, size: (u32, u32), format: u32, stride: u64, offset: u64) -> Result<(), u32> {
        if screen != 0 || id == 0 {
            return self.show(rect, screen, id);
        }
        let blob = *self.blob(id).filter(|blob| blob.address != 0).ok_or(WRONG_RESOURCE)?;
        let (order, _) = bytes_of(format).ok_or(WRONG_PARAMETER)?;
        // All of them come from 32 bits, so nothing overflows.
        let end = offset + stride * (size.1 as u64).saturating_sub(1) + size.0 as u64 * 4;
        if !rect.inside(size.0, size.1)
            || !(1..=MAX_WIDTH).contains(&rect.width)
            || !(1..=MAX_HEIGHT).contains(&rect.height)
            || stride < size.0 as u64 * 4
            || end > blob.bytes
        {
            return Err(WRONG_PARAMETER);
        }
        self.changed = true;
        self.screen = Some(Screen { id, rect, layout: Some(Layout { order, stride, offset }) });
        Ok(())
    }

    fn point(&mut self, command: u32, reader: &mut Reader) -> Result<(), u32> {
        let mut values = [0; 7];
        for value in &mut values {
            *value = reader.u32().ok_or(WRONG_PARAMETER)?;
        }
        // The hot spot does not matter, because the position is that of the corner.
        let [screen, x, y, _, id, _, _] = values;
        if screen != 0 {
            return Err(WRONG_SCANOUT);
        }
        (self.pointer.x, self.pointer.y) = (x as i32, y as i32);
        self.changed = true;
        if command == MOVE_CURSOR {
            return Ok(());
        }
        self.pointer.image.clear();
        if id == 0 {
            return Ok(());
        }
        let resource = self.resources.get(&id).ok_or(WRONG_RESOURCE)?;
        if (resource.width, resource.height) != (POINTER_SIDE, POINTER_SIDE) {
            return Err(WRONG_PARAMETER);
        }
        self.pointer.image = resource
            .pixels
            .chunks_exact(4)
            .map(|p| color(resource.order, p) & 0xff_ffff | (p[resource.alpha as usize] as u32) << 24)
            .collect();
        Ok(())
    }

    pub fn shows(&self) -> bool {
        self.screen.is_some()
    }

    /// The guest shows a pointer of its own.
    pub fn has_pointer(&self) -> bool {
        self.screen.is_some() && !self.pointer.image.is_empty()
    }

    /// Draw the picture if the guest uses the card for it, otherwise the old
    /// VGA picture counts. Returns its size and whether it differs from before.
    pub fn render(&mut self, pixels: &mut [u32]) -> Option<(usize, usize, bool)> {
        let Screen { id, rect, layout } = self.screen?;
        let (width, height) = (rect.width as usize, rect.height as usize);
        let left = rect.x as usize * 4;
        // Address of the first row, for memory of the host
        let (order, memory) = match layout {
            None => (self.resources.get(&id)?.order, None),
            Some(layout) => {
                let start = self.blob(id)?.address + layout.offset + layout.stride * rect.y as u64;
                (layout.order, Some((start as usize + left, layout.stride as usize)))
            }
        };
        let pixels = pixels.get_mut(..width * height)?;
        if !core::mem::take(&mut self.changed) {
            return Some((width, height, false));
        }
        let mut differs = 0;
        let mut line = alloc::vec![0; width];
        let mut copy = alloc::vec![0; if memory.is_some() { width * 4 } else { 0 }];
        for (y, shown) in pixels.chunks_exact_mut(width).enumerate() {
            let row = match memory {
                Some((start, stride)) => {
                    // SAFETY: `show_blob` has checked that the picture lies
                    // inside the memory, which stays until `free` drops the
                    // resource. The guest may draw meanwhile, so nothing here
                    // refers to it.
                    unsafe { core::ptr::copy_nonoverlapping((start + y * stride) as *const u8, copy.as_mut_ptr(), copy.len()) };
                    &copy[..]
                }
                None => {
                    let resource = self.resources.get(&id)?;
                    let start = (rect.y as usize + y) * resource.width as usize * 4 + left;
                    &resource.pixels[start..start + width * 4]
                }
            };
            if order == [2, 1, 0] {
                for (to, from) in line.iter_mut().zip(row.chunks_exact(4)) {
                    *to = u32::from_le_bytes([from[0], from[1], from[2], 255]);
                }
            } else {
                for (to, from) in line.iter_mut().zip(row.chunks_exact(4)) {
                    *to = color(order, from);
                }
            }
            self.pointer.draw(y as i32, &mut line);
            for (to, from) in shown.iter_mut().zip(&line) {
                differs |= *to ^ *from;
                *to = *from;
            }
        }
        Some((width, height, differs != 0))
    }
}

/// Positions of red, green, blue and of the remaining byte in memory
fn bytes_of(format: u32) -> Option<([u8; 3], u8)> {
    Some(match format {
        1 | 2 => ([2, 1, 0], 3),
        3 | 4 => ([1, 2, 3], 0),
        67 | 134 => ([0, 1, 2], 3),
        68 | 121 => ([3, 2, 1], 0),
        _ => return None,
    })
}

fn color(order: [u8; 3], pixel: &[u8]) -> u32 {
    let [r, g, b] = order.map(|at| pixel[at as usize] as u32);
    0xff00_0000 | r << 16 | g << 8 | b
}

impl Resource {
    /// Copy a part of the picture from the memory of the guest. `offset` is the
    /// place of its first pixel there, and rows are as long as the picture.
    fn take(&mut self, rect: Rect, offset: u64, ram: &[u8]) -> Option<()> {
        if !rect.inside(self.width, self.height) {
            return None;
        }
        let stride = self.width as usize * 4;
        let bytes = rect.width as usize * 4;
        let first = usize::try_from(offset).ok()?;
        // Full rows are one piece.
        let (count, bytes) = if bytes == stride {
            (1.min(rect.height as usize), bytes * rect.height as usize)
        } else {
            (rect.height as usize, bytes)
        };
        let mut place = Place { backing: &self.backing, start: 0 };
        for row in 0..count {
            let to = (rect.y as usize + row) * stride + rect.x as usize * 4;
            place.copy(first.checked_add(row * stride)?, &mut self.pixels[to..to + bytes], ram)?;
        }
        Some(())
    }
}

/// Reads scattered memory from front to back.
struct Place<'a> {
    backing: &'a [Range<usize>],
    /// Bytes before the first range that is left
    start: usize,
}

impl Place<'_> {
    fn copy(&mut self, mut offset: usize, mut to: &mut [u8], ram: &[u8]) -> Option<()> {
        while !to.is_empty() {
            let part = self.backing.first()?;
            let skip = offset.checked_sub(self.start)?;
            if skip >= part.len() {
                self.start += part.len();
                self.backing = &self.backing[1..];
                continue;
            }
            let bytes = to.len().min(part.len() - skip);
            let from = ram.get(part.start + skip..part.start + skip + bytes)?;
            let (now, later) = to.split_at_mut(bytes);
            now.copy_from_slice(from);
            to = later;
            offset += bytes;
        }
        Some(())
    }
}

impl Pointer {
    /// Draw its part of row `y`. The colors already include the alpha.
    fn draw(&self, y: i32, line: &mut [u32]) {
        let side = POINTER_SIDE as i32;
        let row = y.wrapping_sub(self.y);
        if self.image.is_empty() || !(0..side).contains(&row) {
            return;
        }
        let image = &self.image[(row * side) as usize..][..side as usize];
        for (column, &color) in image.iter().enumerate() {
            let Some(under) = usize::try_from(self.x.wrapping_add(column as i32)).ok().and_then(|x| line.get_mut(x))
            else {
                continue;
            };
            let rest = 255 - (color >> 24);
            let mix = |shift: u32| {
                let sum = (color >> shift & 255) + ((*under >> shift & 255) * rest + 127) / 255;
                sum.min(255) << shift
            };
            *under = 0xff00_0000 | mix(16) | mix(8) | mix(0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{super::{queue::tests::descriptor, tests::start, NOTIFY}, *};
    use alloc::vec;

    const RAM: usize = 0x40000;

    struct Guest {
        gpu: Gpu,
        ram: Vec<u8>,
        sent: [u16; 2],
    }

    impl Guest {
        fn new() -> Self {
            let mut gpu = Gpu::new(1024, 768);
            start(&mut gpu.transport, 0);
            Self { gpu, ram: vec![0; RAM], sent: [0; 2] }
        }

        /// Send a command and return the kind of the answer.
        fn send(&mut self, queue: usize, command: u32, words: &[u32]) -> u32 {
            let base = 0x1000 * (queue + 1);
            let request: Vec<u8> =
                [command, FENCE, 7, 8, 9, 0].iter().chain(words).flat_map(|w| w.to_le_bytes()).collect();
            self.ram[0x8000..0x8000 + request.len()].copy_from_slice(&request);
            self.ram[0x9000..0x9200].fill(0xaa);
            descriptor(&mut self.ram, base, 0x8000, request.len() as u32, 1, 1);
            descriptor(&mut self.ram, base + 16, 0x9000, 0x200, 2, 0);
            self.sent[queue] += 1;
            self.ram[base + 0x402..base + 0x404].copy_from_slice(&self.sent[queue].to_le_bytes());
            self.gpu.write(NOTIFY + 4 * queue as u32, 2, queue as u64);
            self.gpu.tick(&mut self.ram);
            assert_eq!(&self.ram[base + 0x802..base + 0x804], &self.sent[queue].to_le_bytes());
            // The fence comes back.
            assert_eq!((self.word(0x9004), self.word(0x9008), self.word(0x9010)), (FENCE, 7, 9));
            self.word(0x9000)
        }

        fn word(&self, at: usize) -> u32 {
            u32::from_le_bytes(self.ram[at..at + 4].try_into().unwrap())
        }

        /// A picture of 4 x 2 pixels, scattered over two places.
        fn picture(&mut self, id: u32, format: u32) {
            assert_eq!(self.send(0, RESOURCE_CREATE_2D, &[id, format, 4, 2]), OK);
            assert_eq!(self.send(0, ATTACH_BACKING, &[id, 2, 0xa000, 0, 20, 0, 0xb000, 0, 12, 0]), OK);
            for pixel in 0..8usize {
                let at = if pixel < 5 { 0xa000 + pixel * 4 } else { 0xb000 + (pixel - 5) * 4 };
                self.ram[at..at + 4].copy_from_slice(&[pixel as u8, 0x10, 0x20, 0x30]);
            }
        }
    }

    #[test]
    fn a_picture_reaches_the_screen() {
        let mut guest = Guest::new();
        let mut screen = vec![0; 64];
        assert_eq!(guest.gpu.render(&mut screen), None);
        guest.picture(1, 2);
        assert_eq!(guest.send(0, SET_SCANOUT, &[0, 0, 4, 2, 0, 1]), OK);
        assert_eq!(guest.gpu.render(&mut screen), Some((4, 2, true)));
        assert_eq!(screen[0], 0xff00_0000);
        assert_eq!(guest.send(0, TRANSFER_TO_HOST_2D, &[0, 0, 4, 2, 0, 0, 1, 0]), OK);
        assert_eq!(guest.send(0, RESOURCE_FLUSH, &[0, 0, 4, 2, 1, 0]), OK);
        assert_eq!(guest.gpu.render(&mut screen), Some((4, 2, true)));
        assert_eq!(screen[..8], core::array::from_fn::<_, 8, _>(|n| 0xff20_1000 + n as u32));
        // Nothing new, and a flush without a change.
        assert_eq!(guest.gpu.render(&mut screen), Some((4, 2, false)));
        assert_eq!(guest.send(0, RESOURCE_FLUSH, &[0, 0, 4, 2, 1, 0]), OK);
        assert_eq!(guest.gpu.render(&mut screen), Some((4, 2, false)));
        // A part: the two pixels in the middle of the second row.
        guest.ram[0xb000] = 99;
        guest.ram[0xa000 + 16] = 98;
        assert_eq!(guest.send(0, TRANSFER_TO_HOST_2D, &[1, 1, 2, 1, 20, 0, 1, 0]), OK);
        guest.send(0, RESOURCE_FLUSH, &[1, 1, 2, 1, 1, 0]);
        guest.gpu.render(&mut screen);
        assert_eq!((screen[4] & 255, screen[5] & 255, screen[6] & 255), (4, 99, 6));
        assert_eq!(guest.send(0, RESOURCE_UNREF, &[1, 0]), OK);
        assert_eq!(guest.gpu.render(&mut screen), None);
    }

    #[test]
    fn colors_follow_the_format() {
        for (format, color) in [(1, 0x20_1005), (4, 0x10_2030), (67, 0x05_1020), (68, 0x30_2010)] {
            let mut guest = Guest::new();
            let mut screen = vec![0; 8];
            guest.picture(3, format);
            guest.send(0, TRANSFER_TO_HOST_2D, &[0, 0, 4, 2, 0, 0, 3, 0]);
            guest.send(0, SET_SCANOUT, &[1, 1, 3, 1, 0, 3]);
            assert_eq!(guest.gpu.render(&mut screen), Some((3, 1, true)));
            assert_eq!(screen[0], 0xff00_0000 | color, "format {format}");
        }
    }

    #[test]
    fn the_window_decides_the_size() {
        let mut guest = Guest::new();
        guest.gpu.resize(1300, 9000);
        assert!(guest.gpu.transport.irq());
        assert_eq!(guest.gpu.read(DEVICE, 4), DISPLAY_CHANGED);
        guest.gpu.write(DEVICE + 4, 4, 1);
        assert_eq!((guest.gpu.read(DEVICE, 4), guest.gpu.read(DEVICE + 8, 4)), (0, 1));
        assert_eq!(guest.send(0, GET_DISPLAY_INFO, &[]), OK_DISPLAY_INFO);
        assert_eq!(core::array::from_fn(|n| guest.word(0x9018 + 4 * n)), [0, 0, 1300, MAX_HEIGHT, 1, 0, 0]);
    }

    #[test]
    fn the_pointer_is_mixed_in_and_may_leave_the_screen() {
        let mut guest = Guest::new();
        guest.picture(1, 2);
        guest.send(0, SET_SCANOUT, &[0, 0, 4, 2, 0, 1]);
        assert_eq!(guest.send(0, RESOURCE_CREATE_2D, &[2, 2, 64, 64]), OK);
        // Half transparent, with the alpha already in its colors
        for at in (0x10000..0x14000).step_by(4) {
            guest.ram[at..at + 4].copy_from_slice(&[10, 20, 30, 128]);
        }
        guest.send(0, ATTACH_BACKING, &[2, 1, 0x10000, 0, 0x4000, 0]);
        guest.send(0, TRANSFER_TO_HOST_2D, &[0, 0, 64, 64, 0, 0, 2, 0]);
        assert_eq!(guest.send(1, UPDATE_CURSOR, &[0, 2, 1, 0, 2, 0, 0, 0]), OK);
        let mut screen = vec![0; 8];
        guest.gpu.render(&mut screen);
        assert_eq!(screen, [0xff00_0000, 0xff00_0000, 0xff00_0000, 0xff00_0000, 0xff00_0000, 0xff00_0000, 0xff1e_140a, 0xff1e_140a]);
        for (x, y) in [(-63i32 as u32, 0), (u32::MAX / 2, 5), (0x8000_0000, 0x8000_0000)] {
            assert_eq!(guest.send(1, MOVE_CURSOR, &[0, x, y, 0, 0, 0, 0, 0]), OK);
            guest.gpu.render(&mut screen);
            assert_eq!(screen[0] != 0xff00_0000, x == -63i32 as u32);
        }
        assert_eq!(guest.send(1, UPDATE_CURSOR, &[0, 0, 0, 0, 1, 0, 0, 0]), WRONG_PARAMETER);
        assert_eq!(guest.send(1, UPDATE_CURSOR, &[0, 0, 0, 0, 0, 0, 0, 0]), OK);
        assert_eq!(guest.send(1, RESOURCE_UNREF, &[1, 0]), ERROR);
    }

    #[test]
    fn wrong_values_change_nothing() {
        let mut guest = Guest::new();
        guest.picture(1, 1);
        let big = u32::MAX;
        for (command, words, error) in [
            (RESOURCE_CREATE_2D, &[1, 1, 4, 4][..], WRONG_RESOURCE),
            (RESOURCE_CREATE_2D, &[0, 1, 4, 4], WRONG_RESOURCE),
            (RESOURCE_CREATE_2D, &[2, 5, 4, 4], WRONG_PARAMETER),
            (RESOURCE_CREATE_2D, &[2, 1, 0, 4], WRONG_PARAMETER),
            (RESOURCE_CREATE_2D, &[2, 1, big, big], WRONG_PARAMETER),
            (RESOURCE_CREATE_2D, &[2, 1, 4], WRONG_PARAMETER),
            (RESOURCE_CREATE_2D, &[2, 1, MAX_SIDE, MAX_SIDE], OUT_OF_MEMORY),
            (RESOURCE_UNREF, &[9, 0], WRONG_RESOURCE),
            (SET_SCANOUT, &[0, 0, 4, 2, 1, 1], WRONG_SCANOUT),
            (SET_SCANOUT, &[0, 0, 4, 2, 0, 9], WRONG_RESOURCE),
            (SET_SCANOUT, &[big, 0, 4, 2, 0, 1], WRONG_PARAMETER),
            (SET_SCANOUT, &[0, 0, 0, 0, 0, 1], WRONG_PARAMETER),
            (SET_SCANOUT, &[0, 0, 4, 3, 0, 1], WRONG_PARAMETER),
            (RESOURCE_FLUSH, &[0, 1, 4, 2, 1, 0], WRONG_PARAMETER),
            (TRANSFER_TO_HOST_2D, &[0, 0, 5, 2, 0, 0, 1, 0], WRONG_PARAMETER),
            (TRANSFER_TO_HOST_2D, &[0, 0, 4, 2, 4, 0, 1, 0], WRONG_PARAMETER),
            (TRANSFER_TO_HOST_2D, &[0, 1, 1, 1, big, big, 1, 0], WRONG_PARAMETER),
            (ATTACH_BACKING, &[1, 1, 0, 0, 16, 0], ERROR),
            (ATTACH_BACKING, &[2, big, 0, 0, 16, 0], WRONG_PARAMETER),
            (ATTACH_BACKING, &[2, 1, RAM as u32 - 1, 0, 2, 0], WRONG_PARAMETER),
            (ATTACH_BACKING, &[2, 1, big, big, 2, 0], WRONG_PARAMETER),
            (DETACH_BACKING, &[1, 0], OK),
            (TRANSFER_TO_HOST_2D, &[0, 0, 4, 2, 0, 0, 1, 0], WRONG_PARAMETER),
            (0x207, &[0; 8], ERROR),
        ] {
            assert_eq!(guest.send(0, command, words), error, "{command:#x} {words:?}");
        }
        assert_eq!(guest.gpu.screen, None);
        // A restart of the driver forgets everything.
        guest.gpu.write(0x14, 1, 0);
        guest.gpu.tick(&mut []);
        assert!(guest.gpu.resources.is_empty());
    }

    /// Send a command for 3D, which is not answered at once.
    fn order(guest: &mut Guest, flags: u32, command: u32, context: u32, words: &[u32]) -> Vec<Job> {
        let request: Vec<u8> =
            [command, flags, 7, 8, context, 5].iter().chain(words).flat_map(|w| w.to_le_bytes()).collect();
        guest.ram[0x8000..0x8000 + request.len()].copy_from_slice(&request);
        guest.ram[0x9000..0x9200].fill(0xaa);
        descriptor(&mut guest.ram, 0x1000, 0x8000, request.len() as u32, 1, 1);
        descriptor(&mut guest.ram, 0x1010, 0x9000, 0x200, 2, 0);
        guest.sent[0] += 1;
        guest.ram[0x1402..0x1404].copy_from_slice(&guest.sent[0].to_le_bytes());
        guest.gpu.write(NOTIFY, 2, 0);
        guest.gpu.tick(&mut guest.ram);
        guest.gpu.take_orders()
    }

    fn accelerated() -> Guest {
        let mut guest = Guest::new();
        guest.gpu.accelerate(vec![3; 200]);
        start(&mut guest.gpu.transport, acceleration::FEATURES);
        guest
    }

    /// Finish the only order and return the kind of the answer.
    fn finish(guest: &mut Guest, orders: &[Job], result: Result<u64, u32>) -> u32 {
        assert_eq!((orders.len(), guest.word(0x9000)), (1, 0xaaaa_aaaa));
        guest.gpu.finish(Done { ticket: orders[0].ticket, result }, &mut guest.ram);
        guest.word(0x9000)
    }

    use super::renderer::{Done, Job, Order};

    #[test]
    fn orders_for_3d_are_answered_when_they_are_done() {
        let mut guest = accelerated();
        assert_eq!(guest.gpu.read(DEVICE + 12, 4), 1);
        assert_eq!(guest.send(0, GET_CAPSET_INFO, &[0, 0]), OK_CAPSET_INFO);
        assert_eq!((guest.word(0x9018), guest.word(0x9020)), (4, 200));
        assert_eq!(guest.send(0, GET_CAPSET, &[4, 0]), OK_CAPSET);
        assert_eq!((guest.word(0x9018), guest.word(0x90dc), guest.word(0x90e0)), (0x0303_0303, 0x0303_0303, 0xaaaa_aaaa));
        assert_eq!(guest.send(0, GET_CAPSET, &[2, 0]), WRONG_PARAMETER);

        let orders = order(&mut guest, 0, 0x200, 6, &[0, 4]);
        assert_eq!(orders[0].order, Order::Open { context: 6 });
        assert_eq!(finish(&mut guest, &orders, Ok(0)), OK);
        // A fence on timeline 5, and one on the first
        for (flags, timeline) in [(3, Some(5)), (1, Some(0)), (0, None)] {
            let orders = order(&mut guest, flags, 0x207, 6, &[8, 0, 1, 2]);
            assert_eq!(orders[0].order, Order::Commands { context: 6, data: vec![1, 0, 0, 0, 2, 0, 0, 0] });
            assert_eq!(orders[0].fence, timeline);
            assert_eq!(finish(&mut guest, &orders, Ok(0)), OK);
            assert_eq!(guest.word(0x9004), flags);
        }
        let orders = order(&mut guest, 0, 0x208, 0, &[9, 0, 0x1000, 0]);
        assert_eq!(orders[0].order, Order::Show { number: 9, offset: 0x1000 });
        assert_eq!((finish(&mut guest, &orders, Ok(0)), guest.word(0x9018)), (0x1106, 1));
        let orders = order(&mut guest, 0, 0x209, 0, &[9, 0]);
        assert_eq!(finish(&mut guest, &orders, Err(ERROR)), ERROR);
    }

    #[test]
    fn memory_of_the_host_reaches_the_screen() {
        let mut guest = accelerated();
        let picture: Vec<u32> = (0..64).collect();
        let create = [9, 2, 1, 0, 77, 0, 256, 0];
        let orders = order(&mut guest, 0, 0x10c, 6, &create);
        assert_eq!(orders[0].order, Order::Create { context: 6, number: 9, bytes: 256, object: 77 });
        let show = |stride, offset, width, height| [1, 1, 3, 2, 0, 9, width, height, 2, 0, stride, 0, 0, 0, offset, 0, 0, 0];
        // It does not exist yet.
        assert_eq!(guest.gpu.show_blob(Rect { x: 0, y: 0, width: 4, height: 2 }, 0, 9, (4, 2), 2, 16, 0), Err(WRONG_RESOURCE));
        assert_eq!(finish(&mut guest, &orders, Ok(picture.as_ptr() as u64)), OK);
        assert_eq!(guest.send(0, SET_SCANOUT_BLOB, &show(32, 16, 6, 4)), OK);
        let mut screen = vec![0; 6];
        assert_eq!(guest.gpu.render(&mut screen), Some((3, 2, true)));
        assert_eq!(screen, [13, 14, 15, 21, 22, 23].map(|n| 0xff00_0000 + n));
        assert_eq!(guest.send(0, RESOURCE_FLUSH, &[0, 0, 4, 4, 9, 0]), OK);
        assert_eq!(guest.gpu.render(&mut screen), Some((3, 2, false)));
        // Pictures that would reach over the end
        for (stride, offset, width, height) in
            [(32, 0, 6, 9), (32, 252, 6, 1), (20, 0, 6, 4), (u32::MAX, u32::MAX, 6, u32::MAX), (32, 0, 3, 4), (32, 0, u32::MAX, 3)]
        {
            assert_eq!(guest.send(0, SET_SCANOUT_BLOB, &show(stride, offset, width, height)), WRONG_PARAMETER);
        }
        assert_eq!(guest.send(0, RESOURCE_CREATE_2D, &[9, 1, 4, 4]), WRONG_RESOURCE);
        // The number is free again before the renderer has let go of the memory.
        assert_eq!(guest.send(0, RESOURCE_UNREF, &[9, 0]), OK);
        assert_eq!(guest.gpu.take_orders()[0], Job { ticket: 0, order: Order::Free { number: 9 }, fence: None });
        assert_eq!((guest.gpu.render(&mut screen), guest.send(0, RESOURCE_UNREF, &[9, 0])), (None, WRONG_RESOURCE));
    }

    #[test]
    fn wrong_values_for_3d_give_no_orders() {
        let mut guest = accelerated();
        guest.picture(1, 1);
        let big = u32::MAX;
        for (command, words, answer) in [
            (0x200, &[0, 1][..], ERROR),
            (0x200, &[0], WRONG_PARAMETER),
            (0x202, &[1, 0], OK),
            (0x202, &[2, 0], WRONG_RESOURCE),
            (0x204, &[0; 12], ERROR),
            (0x207, &[8, 0, 1], WRONG_PARAMETER),
            (0x207, &[3, 0, 1], WRONG_PARAMETER),
            (0x207, &[big, 0, 1], WRONG_PARAMETER),
            (0x208, &[1], WRONG_PARAMETER),
            (0x10c, &[1, 2, 0, 0, 0, 0, 64, 0], WRONG_RESOURCE),
            (0x10c, &[0, 2, 0, 0, 0, 0, 64, 0], WRONG_RESOURCE),
            (0x10c, &[3, 1, 0, 1, 0, 0, 64, 0], ERROR),
            (0x10c, &[3, 2, 0, big, 0, 0, 64, 0], ERROR),
            (0x10c, &[3, 2, 0, 0, 0, 0, 64], WRONG_PARAMETER),
        ] {
            assert_eq!(guest.send(0, command, words), answer, "{command:#x} {words:?}");
            assert!(guest.gpu.take_orders().is_empty());
        }
        // Memory that could not be created leaves nothing behind.
        let orders = order(&mut guest, 0, 0x10c, 6, &[3, 2, 0, 0, 0, 0, 64, 0]);
        assert_eq!(finish(&mut guest, &orders, Err(OUT_OF_MEMORY)), OUT_OF_MEMORY);
        assert!(guest.gpu.acceleration.as_ref().unwrap().blobs.is_empty());
        // Nobody waits for an answer after a restart of the driver.
        let orders = order(&mut guest, 0, 0x200, 6, &[0, 4]);
        guest.gpu.write(0x14, 1, 0);
        guest.gpu.tick(&mut []);
        assert_eq!(guest.gpu.take_orders()[0].order, Order::Reset);
        assert_eq!(finish(&mut guest, &orders, Ok(0)), 0xaaaa_aaaa);
        // The window follows the guest, one order for each change.
        guest.gpu.place_window(Some(1 << 40));
        guest.gpu.place_window(Some(1 << 40));
        assert_eq!(guest.gpu.take_orders().len(), 1);
        // Without 3D the card refuses all of it.
        assert_eq!(Guest::new().send(0, 0x200, &[0, 4]), ERROR);
    }

    #[test]
    fn a_driver_that_never_waits_is_held_back() {
        let mut guest = accelerated();
        let mut orders = Vec::new();
        for _ in 0..300 {
            orders.extend(order(&mut guest, 0, 0x207, 6, &[0, 0]));
            if guest.gpu.acceleration.as_ref().unwrap().full() {
                break;
            }
        }
        assert_eq!(orders.len(), super::super::queue::SIZE as usize);
        assert!(order(&mut guest, 0, 0x207, 6, &[0, 0]).is_empty());
        guest.gpu.finish(Done { ticket: orders[0].ticket, result: Ok(0) }, &mut guest.ram);
        guest.gpu.tick(&mut guest.ram);
        assert_eq!(guest.gpu.take_orders().len(), 1);
    }
}
