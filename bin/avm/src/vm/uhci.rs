//! PIIX3 UHCI. Only USB guest physical addresses in regular RAM are
//! accepted. A cyclic guest schedule never keeps the host in this loop.
mod audio;
mod gamepad;
mod hid;
use hid::Device;
/// Frames (1 ms each) handled in one pass, and how many may wait for later ones.
const PASS: u32 = 8;
const BACKLOG: u32 = 250;
/// How long the frames wait for a guest that has no sound ready yet.
const PATIENCE: u32 = 40;
/// How many frames a guest may leave out before sound it has queued already.
const LEFT_OUT: u16 = 8;
const ACTIVE: u32 = 1 << 23;
const IOC: u32 = 1 << 24;
const SPD: u32 = 1 << 29;
const STALL: u32 = 1 << 22;
const NAK: u32 = 1 << 19;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Controller {
    cmd: u16,
    status: u16,
    intr: u16,
    sources: u16,
    frame: u16,
    base: u32,
    sof: u8,
    port: [u16; 2],
    peripheral: bool,
    audio: bool,
    speaker: audio::Speaker,
    microphone: bool,
    pad: Option<gamepad::Pad>,
    pad_error: bool,
    devices: [Device; 2],
    last: u32,
    extended: bool,
    pos: (u16, u16),
}

impl Default for Controller {
    fn default() -> Self {
        Self {
            cmd: 0,
            status: 0,
            intr: 0,
            sources: 0,
            frame: 0,
            base: 0,
            sof: 64,
            port: [0x1a3; 2],
            peripheral: false,
            audio: false,
            speaker: audio::Speaker::default(),
            microphone: false,
            pad: None,
            pad_error: false,
            devices: [Device::new(true), Device::new(false)],
            last: 0,
            extended: false,
            pos: (0, 0),
        }
    }
}

fn read(ram: &[u8], addr: usize) -> Option<u32> {
    Some(u32::from_le_bytes(
        ram.get(addr..addr + 4)?.try_into().ok()?,
    ))
}
fn write(ram: &mut [u8], addr: usize, data: u32) -> Option<()> {
    ram.get_mut(addr..addr + 4)?
        .copy_from_slice(&data.to_le_bytes());
    Some(())
}

impl Controller {
    // The Windows UHCI driver scans only the two standard root ports.
    // Present a second host controller for full-speed peripherals.
    pub fn sound(microphone: bool) -> Self {
        Self { speaker: audio::Speaker::new(microphone), microphone, ..Self::peripherals(true) }
    }
    pub fn peripherals(audio: bool) -> Self {
        Self {
            port: [0x80, if audio { 0x83 } else { 0x80 }],
            peripheral: true,
            audio,
            ..Self::default()
        }
    }
    #[cfg(not(target_os = "linux"))]
    pub fn select_pad(&mut self, token: u32) {
        if self.audio || !self.peripheral {
            return;
        }
        if token == 0 {
            self.pad = None;
            self.pad_error = false;
            self.port[1] = 0x82;
        } else if self.pad.is_none() {
            self.pad = gamepad::Pad::open(token);
            self.pad_error = self.pad.is_none();
            if !self.pad_error {
                self.port[1] = 0x83;
            }
        }
    }
    #[cfg(not(target_os = "linux"))]
    pub fn pad_token(&self) -> u32 {
        if self.pad_error {
            u32::MAX
        } else {
            self.pad.as_ref().map_or(0, gamepad::Pad::token)
        }
    }
    fn online(&self, index: usize) -> bool {
        self.cmd & 1 != 0 && self.port[index] & 0x1204 == 4 && self.devices[index].in_use()
    }
    pub fn key(&mut self, code: u8) -> bool {
        let active = self.online(0);
        if code == 0xe0 {
            self.extended = true;
        } else {
            let sc = (code & 127) | ((core::mem::take(&mut self.extended) as u8) << 7);
            if active {
                self.devices[0].key(sc, code < 128);
            }
        }
        active
    }
    pub fn position(&mut self, x: u16, y: u16) {
        self.pos = (x, y);
    }
    pub fn mouse(&mut self, buttons: u8) -> bool {
        if !self.online(1) {
            return false;
        }
        self.devices[1].mouse(buttons, self.pos.0, self.pos.1, -((buttons as i8) >> 4));
        true
    }
    pub fn irq(&self) -> bool {
        self.status & 0x18 != 0 || self.intr & self.sources != 0
    }
    pub fn io(&mut self, offset: u16, size: u8, value: Option<u32>) -> u32 {
        // UHCI register accesses are word wide, except FLBASEADD and SOFMOD.
        if offset == 8 && size == 4 {
            if let Some(v) = value {
                self.base = v & !4095;
            }
            return self.base;
        }
        if offset == 12 && size == 1 {
            if let Some(v) = value {
                self.sof = v as u8 & 127;
            }
            return self.sof as u32;
        }
        if size != 2 {
            return !0;
        }
        let value = value.map(|v| v as u16);
        let v = match offset {
            0 => {
                if let Some(v) = value {
                    if v & 6 != 0 {
                        *self = if self.peripheral {
                            let mut reset =
                                if self.audio { Self::sound(self.microphone) } else { Self::peripherals(false) };
                            if let Some(mut pad) = self.pad.take() {
                                pad.reset();
                                reset.pad = Some(pad);
                                reset.port[1] = 0x83;
                            }
                            reset
                        } else {
                            Self::default()
                        };
                        self.cmd = v & 4;
                    } else {
                        self.cmd = v & 0xf9;
                    }
                }
                self.cmd
            }
            2 => {
                if let Some(v) = value {
                    self.status &= !(v & 31);
                    if v & 1 != 0 {
                        self.sources &= !12;
                    }
                    if v & 2 != 0 {
                        self.sources &= !1;
                    }
                    if v & 4 != 0 {
                        self.sources &= !2;
                    }
                }
                self.status | if self.cmd & 1 == 0 { 32 } else { 0 }
            }
            4 => {
                if let Some(v) = value {
                    self.intr = v & 15;
                }
                self.intr
            }
            6 => {
                if let Some(v) = value.filter(|_| self.cmd & 1 == 0) {
                    self.frame = v & 2047;
                }
                self.frame
            }
            8 => {
                if let Some(v) = value {
                    self.base = (self.base & 0xffff0000) | u32::from(v & 0xf000);
                }
                self.base as u16
            }
            10 => {
                if let Some(v) = value {
                    self.base = (self.base & 0xffff) | (u32::from(v) << 16);
                }
                (self.base >> 16) as u16
            }
            16 | 18 => {
                let p = ((offset - 16) / 2) as usize;
                if let Some(v) = value {
                    let mut flags = v & 0x1244;
                    if flags & 0x200 != 0 {
                        flags &= !4;
                        if self.peripheral {
                            if p == 1 {
                                if let Some(pad) = self.pad.as_mut() {
                                    pad.reset();
                                }
                                self.speaker = audio::Speaker::new(self.microphone);
                            }
                        } else {
                            self.devices[p] = Device::new(p == 0);
                        }
                    }
                    self.port[p] = (self.port[p] & !(0x1244 | (v & 10))) | flags;
                }
                self.port[p]
            }
            _ => 0xffff,
        };
        u32::from(v)
    }
    pub fn tick(&mut self, now: u32, ram: &mut [u8]) {
        let elapsed = now.wrapping_sub(self.last);
        // The pace of the speaker may have put the next frame a little later.
        if (-16..0).contains(&(elapsed as i32)) {
            return;
        }
        self.last = now;
        #[cfg(not(target_os = "linux"))]
        if self.pad.as_mut().is_some_and(|p| !p.poll(now)) {
            self.select_pad(0);
        }
        if self.cmd & 1 == 0 {
            return;
        }
        // Bound each pass and make up for the rest in the next ones, so the
        // guest can queue new frames in between. Time dropped here is missing
        // in every sound the guest plays: the mixer slowly runs dry.
        let mut left = elapsed.min(PASS + BACKLOG);
        let mut done = 0;
        while left > 0 && done < PASS {
            // A guest queues only some 20 ms of sound. Frames that run ahead of
            // it stay empty, and their sound is lost.
            if self.awaits_sound(ram) {
                // After a hitch Windows leaves some frames out and goes on
                // behind them, and does so again with each buffer. Nothing will
                // come for these frames. They take no time, or their share
                // would be missing in the sound from then on.
                if !(1..=LEFT_OUT).any(|n| self.sound_in(ram, n) == Some(true)) {
                    if left <= PATIENCE {
                        break;
                    }
                    left -= 1;
                }
            } else {
                left -= 1;
            }
            done += 1;
            if self.schedule(ram).is_none() {
                self.status |= 8;
                self.cmd &= !1;
                break;
            }
            self.frame = (self.frame + 1) & 2047;
        }
        self.last = now.wrapping_sub(left);
        #[cfg(not(target_os = "linux"))]
        if elapsed != 0 && self.audio {
            self.speaker.flush(done, super::sound::play);
            if self.speaker.listens() {
                super::sound::listen(now);
            }
            let step = self.speaker.pace(now, || {
                anyos_std::audio::audio_pending_frames()
            });
            self.last = self.last.wrapping_sub(step as u32);
        }
    }
    /// Whether the guest is playing but has nothing in the frame that is next.
    fn awaits_sound(&self, ram: &[u8]) -> bool {
        self.audio && self.speaker.streams() && self.sound_in(ram, 0) == Some(false)
    }
    /// Whether there is sound in the frame that comes after `ahead` others.
    /// Sound sits at the very start of a frame, ahead of all queues.
    fn sound_in(&self, ram: &[u8], ahead: u16) -> Option<bool> {
        let frame = usize::from(self.frame.wrapping_add(ahead) & 1023);
        let mut link = read(ram, self.base as usize + 4 * frame)?;
        // Packets of the microphone may come first.
        for _ in 0..4 {
            if link & 3 != 0 {
                break;
            }
            let transfer = (link & !15) as usize;
            let (follow, flags, token) =
                (read(ram, transfer)?, read(ram, transfer + 4)?, read(ram, transfer + 8)?);
            if flags & ACTIVE != 0 && token as u8 == 0xe1 {
                return Some(true);
            }
            link = follow;
        }
        Some(false)
    }
    fn schedule(&mut self, ram: &mut [u8]) -> Option<()> {
        let mut link = read(ram, self.base as usize + 4 * usize::from(self.frame & 1023))?;
        let mut queue = None;
        let mut next = 1;
        let mut recent = [usize::MAX; 16];
        for step in 0..256 {
            if link & 1 != 0 {
                break;
            }
            let addr = (link & !15) as usize;
            if link & 2 != 0 {
                if recent.contains(&addr) {
                    break;
                }
                recent[step % 16] = addr;
                queue = Some(addr + 4);
                next = read(ram, addr)?;
                link = read(ram, addr + 4)?;
                if link & 1 != 0 {
                    link = next;
                    queue = None;
                }
                continue;
            }
            let follow = read(ram, addr)?;
            let flags = read(ram, addr + 4)?;
            let mut advance = false;
            if flags & ACTIVE != 0 {
                let token = read(ram, addr + 8)?;
                let len = (((token >> 21) + 1) & 0x7ff) as usize;
                let start = if len == 0 {
                    0
                } else {
                    read(ram, addr + 12)? as usize
                };
                let data = ram.get_mut(start..start + len)?;
                let address = ((token >> 8) & 127) as u8;
                let mut result = Err(true);
                if self.peripheral {
                    if let Some(pad) = self
                        .pad
                        .as_mut()
                        .filter(|p| self.port[1] & 0x1204 == 4 && p.addr == address)
                    {
                        result = pad.transact(token as u8, ((token >> 15) & 15) as u8, data);
                    } else if self.audio
                        && self.port[1] & 0x1204 == 4
                        && self.speaker.addr == address
                    {
                        result =
                            self.speaker
                                .transact(token as u8, ((token >> 15) & 15) as u8, data);
                    }
                } else {
                    for port in 0..2 {
                        if self.port[port] & 0x1204 == 4 && self.devices[port].addr == address {
                            result = self.devices[port].transact(
                                token as u8,
                                ((token >> 15) & 15) as u8,
                                data,
                            );
                            break;
                        }
                    }
                }
                let mut done = flags & !(0x7ff | NAK | ACTIVE);
                match result {
                    Ok(n) => {
                        done |= (n as u32).wrapping_sub(1) & 0x7ff;
                        if flags & SPD != 0 && token as u8 == 0x69 && n < len {
                            self.status |= 1;
                            self.sources |= 8;
                        } else {
                            advance = true;
                        }
                    }
                    Err(false) => done = flags | NAK,
                    Err(true) => {
                        done |= STALL | 0x7ff;
                        self.status |= 2;
                        self.sources |= 1;
                    }
                }
                write(ram, addr + 4, done)?;
                if flags & IOC != 0 && done & ACTIVE == 0 {
                    self.status |= 1;
                    self.sources |= 4;
                }
            } else if flags & IOC != 0 {
                // An inactive TD with IOC is used by host drivers as a frame fence.
                self.status |= 1;
                self.sources |= 4;
            }
            if let Some(q) = queue {
                if advance {
                    write(ram, q, follow)?;
                    // UHCI bandwidth reclamation loops back to an earlier
                    // queue for another bulk transaction in the same frame.
                    // Retry only after real progress. The hard step bound
                    // still applies to cyclic or hostile descriptor lists.
                    recent.fill(usize::MAX);
                }
                if !advance || follow & 5 != 4 {
                    queue = None;
                    link = next;
                    continue;
                }
            }
            link = follow;
        }
        Some(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_late_pass_is_made_up_for() {
        let mut u = Controller::default();
        let mut ram = vec![0u8; 8192];
        for n in 0..1024 {
            ram[4096 + n * 4] = 1;
        }
        u.io(8, 4, Some(4096));
        u.io(8, 2, Some(4096));
        u.io(0, 2, Some(1));
        u.tick(100, &mut ram);
        let start = u.frame;
        for _ in 0..20 {
            u.tick(200, &mut ram);
        }
        assert!(u.frame.wrapping_sub(start) & 2047 >= 92);
        // A frame that was put off is not taken for a long pause.
        let start = u.frame;
        u.last = 201;
        u.tick(200, &mut ram);
        u.tick(201, &mut ram);
        assert_eq!(u.frame, start);
        // A long pause is bounded.
        let start = u.frame;
        for _ in 0..200 {
            u.tick(60_000, &mut ram);
        }
        assert_eq!(u32::from(u.frame.wrapping_sub(start) & 2047), PASS + BACKLOG);
    }
    #[test]
    fn frames_wait_for_the_sound_of_the_guest() {
        let mut u = Controller { audio: true, peripheral: true, ..Controller::default() };
        let mut ram = vec![0u8; 16384];
        for n in 0..1024 {
            write(&mut ram, 4096 + n * 4, 1).unwrap();
        }
        u.port[1] = 4;
        u.speaker.play_for_test();
        // Five packets are ready in the frames 0 to 4.
        for n in 0..5usize {
            let td = 8192 + n * 16;
            write(&mut ram, 4096 + n * 4, td as u32).unwrap();
            write(&mut ram, td, 1).unwrap();
            write(&mut ram, td + 4, ACTIVE | 1 << 25).unwrap();
            write(&mut ram, td + 8, 191 << 21 | 1 << 15 | 0xe1).unwrap();
            write(&mut ram, td + 12, 12288).unwrap();
        }
        u.io(8, 4, Some(4096));
        u.io(0, 2, Some(1));
        u.tick(30, &mut ram);
        assert_eq!(u.frame, 5);
        // The next packet arrives late and is played all the same.
        write(&mut ram, 8192 + 4, ACTIVE | 1 << 25).unwrap();
        write(&mut ram, 4096 + 5 * 4, 8192).unwrap();
        u.tick(31, &mut ram);
        assert_eq!((u.frame, u.speaker.frames_for_test()), (6, 6));
        // The guest gave up: the bus moves on in the end.
        for now in 32..200 {
            u.tick(now, &mut ram);
        }
        assert!(u.frame > 100);
    }
    #[test]
    fn frames_that_the_guest_leaves_out_take_no_time() {
        let mut u = Controller { audio: true, peripheral: true, ..Controller::default() };
        let mut ram = vec![0u8; 65536];
        // Twenty packets, five frames without any, as Windows does it.
        for n in 0..1024usize {
            let td = 8192 + n * 16;
            write(&mut ram, 4096 + n * 4, if n % 25 < 20 { td as u32 } else { 1 }).unwrap();
            write(&mut ram, td, 1).unwrap();
            write(&mut ram, td + 4, ACTIVE | 1 << 25).unwrap();
            write(&mut ram, td + 8, 191 << 21 | 1 << 15 | 0xe1).unwrap();
            write(&mut ram, td + 12, 32768).unwrap();
        }
        u.port[1] = 4;
        u.speaker.play_for_test();
        u.io(8, 4, Some(4096));
        u.io(0, 2, Some(1));
        for now in 1..=80 {
            u.tick(now, &mut ram);
        }
        assert_eq!(u.speaker.frames_for_test(), 80);
        assert!((95..=100).contains(&u.frame), "{}", u.frame);
    }
    #[test]
    fn ps2_fallback_then_usb_deferred_address_and_ordered_input() {
        let mut u = Controller::default();
        assert!(!u.key(0x1d));
        assert!(!u.mouse(1));
        u.io(0, 2, Some(1));
        for n in 0..2 {
            u.io(16 + n * 2, 2, Some(0x200));
            u.io(16 + n * 2, 2, Some(4));
            let d = &mut u.devices[n as usize];
            d.transact(0x2d, 0, &mut [0, 5, n as u8 + 1, 0, 0, 0, 0, 0])
                .unwrap();
            assert_eq!(d.addr, 0);
            d.transact(0x69, 0, &mut []).unwrap();
            assert_eq!(d.addr, n as u8 + 1);
            d.transact(0x2d, 0, &mut [0, 9, 1, 0, 0, 0, 0, 0]).unwrap();
            d.transact(0x69, 0, &mut []).unwrap();
        }
        let mut buf = [0; 8];
        for k in [0x1d, 0x38, 0xe0, 0x53, 0xe0, 0xd3, 0xb8, 0x9d] {
            assert!(u.key(k));
        }
        for (m, key) in [(1, 0), (5, 0), (5, 76), (5, 0), (1, 0), (0, 0)] {
            assert_eq!(u.devices[0].transact(0x69, 1, &mut buf), Ok(8));
            assert_eq!(buf, [m, 0, key, 0, 0, 0, 0, 0]);
        }
        assert_eq!(u.devices[0].transact(0x69, 1, &mut buf), Err(false));
        u.position(32767, 16384);
        assert!(u.mouse(1));
        assert!(u.mouse(0xf0));
        assert_eq!(u.devices[1].transact(0x69, 1, &mut buf), Ok(6));
        assert_eq!(buf[..6], [1, 255, 127, 0, 64, 0]);
        assert_eq!(u.devices[1].transact(0x69, 1, &mut buf), Ok(6));
        assert_eq!(buf[..6], [0, 255, 127, 0, 64, 1]);
        u.io(0, 2, Some(2));
        assert!(!u.mouse(0));
        assert!(!u.key(0x0f));
    }

    #[test]
    fn firmware_leaves_the_keys_to_the_ps2_keyboard() {
        let mut u = Controller::default();
        u.io(0, 2, Some(1));
        u.port[0] = 5;
        let mut request = |b: [u8; 8]| {
            u.devices[0].transact(0x2d, 0, &mut b.to_vec()).unwrap();
            u.devices[0].transact(0x69, 0, &mut []).unwrap();
            u.key(0x1e)
        };
        assert!(request([0, 9, 1, 0, 0, 0, 0, 0]));
        // The firmware selects the boot protocol, a driver the full one.
        assert!(!request([0x21, 11, 0, 0, 0, 0, 0, 0]));
        assert!(request([0x21, 11, 1, 0, 0, 0, 0, 0]));
    }

    #[test]
    fn dma_frame_completes_queue_and_invalid_dma_halts() {
        for next in [0x1124, 0x1120] {
            // Depth-first or breadth-first via the horizontal reclamation loop.
            dma_queue(next);
        }
    }

    fn dma_queue(next: u32) {
        let mut u = Controller::default();
        let mut ram = alloc::vec![0;8192];
        write(&mut ram, 0, 0x1002).unwrap();
        write(&mut ram, 0x1000, 0x1002).unwrap();
        write(&mut ram, 0x1004, 0x1100).unwrap();
        write(&mut ram, 0x1100, next).unwrap();
        write(&mut ram, 0x1104, ACTIVE).unwrap();
        write(&mut ram, 0x1108, 0x2d | (7 << 21)).unwrap();
        write(&mut ram, 0x110c, 0x1200).unwrap();
        ram[0x1200..0x1208].copy_from_slice(&[0x80, 6, 0, 1, 0, 0, 8, 0]);
        write(&mut ram, 0x1120, 1).unwrap();
        write(&mut ram, 0x1124, ACTIVE | IOC).unwrap();
        write(&mut ram, 0x1128, 0x69 | (7 << 21)).unwrap();
        write(&mut ram, 0x112c, 0x1210).unwrap();
        u.io(16, 2, Some(4));
        u.io(4, 2, Some(4));
        u.io(0, 2, Some(1));
        u.tick(1, &mut ram);
        assert_eq!(read(&ram, 0x1004), Some(1));
        assert_eq!(ram[0x1210..0x1218], [18, 1, 16, 1, 0, 0, 0, 8]);
        assert!(u.irq());
        u.io(2, 2, Some(1));
        assert!(!u.irq());
        write(&mut ram, 4, 0xfffffff0).unwrap();
        u.tick(2, &mut ram);
        assert_eq!(u.io(2, 2, None), 40);
    }
}
