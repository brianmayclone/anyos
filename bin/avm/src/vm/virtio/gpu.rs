//! Graphics card for pictures without 3D (chapter 5.7). The guest draws in its
//! own memory and says which parts to take over. Resources of the card hold
//! the pictures, one of them is on the screen, a small one is the pointer.
use super::{queue::Request, Transport, DEVICE};
use alloc::{collections::BTreeMap, vec::Vec};
use core::ops::Range;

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
const UPDATE_CURSOR: u32 = 0x300;
const MOVE_CURSOR: u32 = 0x301;

const OK: u32 = 0x1100;
const OK_DISPLAY_INFO: u32 = 0x1101;
const ERROR: u32 = 0x1200;
const OUT_OF_MEMORY: u32 = 0x1201;
const WRONG_SCANOUT: u32 = 0x1202;
const WRONG_RESOURCE: u32 = 0x1203;
const WRONG_PARAMETER: u32 = 0x1205;

/// The answer to this request must not overtake its effect.
const FENCE: u32 = 1;
const HEADER: usize = 24;
/// Longest request: a header and the places of a very scattered picture.
const REQUEST_LIMIT: usize = 1 << 20;
const SCREENS: usize = 16;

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
    screen: Option<(u32, Rect)>,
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
            pointer: Pointer::default(),
            size: (width.clamp(1, MAX_WIDTH), height.clamp(1, MAX_HEIGHT)),
            events: 0,
            changed: false,
        }
    }

    pub fn read(&mut self, offset: u32, width: u8) -> u32 {
        let mut config = [0; 16];
        config[..4].copy_from_slice(&self.events.to_le_bytes());
        config[8] = 1; // Screens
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
        }
        if ram.is_empty() || !self.transport.waiting() {
            return;
        }
        for queue in [CONTROL, CURSOR] {
            // A queue holds at most this many. The rest has to wait, or a
            // guest that never stops would keep the other devices out.
            for _ in 0..super::queue::SIZE {
                let Some(request) = self.transport.request(queue, ram) else { break };
                let written = self.carry_out(queue, &request, ram);
                self.transport.finish(queue, ram, request.head, written);
            }
        }
    }

    fn carry_out(&mut self, queue: usize, request: &Request, ram: &mut [u8]) -> u32 {
        let data = request.data(ram, REQUEST_LIMIT);
        let mut header = [0; HEADER];
        let Some(sent) = data.get(..HEADER) else { return 0 };
        let command = u32::from_le_bytes([sent[0], sent[1], sent[2], sent[3]]);
        // A fence returns with its number, context and ring.
        if sent[4] as u32 & FENCE != 0 {
            header[4..].copy_from_slice(&sent[4..]);
        }
        let mut reader = Reader(&data[HEADER..]);
        let mut answer = Vec::new();
        let result = match (queue, command) {
            (CURSOR, UPDATE_CURSOR | MOVE_CURSOR) => self.point(command, &mut reader),
            (CONTROL, GET_DISPLAY_INFO) => {
                answer = self.display_info();
                Ok(())
            }
            (CONTROL, _) => self.control(command, &mut reader, ram),
            _ => Err(ERROR),
        };
        let kind = match result {
            Ok(()) if command == GET_DISPLAY_INFO => OK_DISPLAY_INFO,
            Ok(()) => OK,
            Err(error) => error,
        };
        header[..4].copy_from_slice(&kind.to_le_bytes());
        answer.splice(0..0, header);
        request.answer(ram, &answer)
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
                if self.screen.is_some_and(|(shown, _)| shown == id) {
                    self.screen = None;
                    self.changed = true;
                }
                self.resources.remove(&id).map(drop).ok_or(WRONG_RESOURCE)
            }
            SET_SCANOUT => {
                let rect = reader.rect()?;
                let (screen, id) = (reader.u32()?, reader.u32()?);
                self.show(rect, screen, id)
            }
            RESOURCE_FLUSH => {
                let rect = reader.rect()?;
                let id = reader.u32()?;
                match self.resources.get(&id) {
                    None => Err(WRONG_RESOURCE),
                    Some(resource) if !rect.inside(resource.width, resource.height) => Err(WRONG_PARAMETER),
                    Some(_) => {
                        self.changed |= self.screen.is_some_and(|(shown, _)| shown == id);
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
        // Order of the bytes in memory
        let (order, alpha) = match format {
            1 | 2 => ([2, 1, 0], 3),
            3 | 4 => ([1, 2, 3], 0),
            67 | 134 => ([0, 1, 2], 3),
            68 | 121 => ([3, 2, 1], 0),
            _ => return Err(WRONG_PARAMETER),
        };
        if id == 0 || self.resources.contains_key(&id) {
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
        self.screen = Some((id, rect));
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
            .map(|p| resource.color(p) & 0xff_ffff | (p[resource.alpha as usize] as u32) << 24)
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
        let (id, rect) = self.screen?;
        let resource = self.resources.get(&id)?;
        let (width, height) = (rect.width as usize, rect.height as usize);
        let pixels = pixels.get_mut(..width * height)?;
        if !core::mem::take(&mut self.changed) {
            return Some((width, height, false));
        }
        let mut differs = 0;
        let stride = resource.width as usize * 4;
        let rows = resource.pixels.chunks_exact(stride).skip(rect.y as usize);
        let mut line = alloc::vec![0; width];
        for (y, (row, shown)) in rows.zip(pixels.chunks_exact_mut(width)).enumerate() {
            let row = &row[rect.x as usize * 4..][..width * 4];
            if resource.order == [2, 1, 0] {
                for (to, from) in line.iter_mut().zip(row.chunks_exact(4)) {
                    *to = u32::from_le_bytes([from[0], from[1], from[2], 255]);
                }
            } else {
                for (to, from) in line.iter_mut().zip(row.chunks_exact(4)) {
                    *to = resource.color(from);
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

impl Resource {
    fn color(&self, pixel: &[u8]) -> u32 {
        let [r, g, b] = self.order.map(|at| pixel[at as usize] as u32);
        0xff00_0000 | r << 16 | g << 8 | b
    }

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
}
