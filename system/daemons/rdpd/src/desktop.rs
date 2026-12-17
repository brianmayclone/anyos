//! Primary-output mirroring for one authorized desktop generation.
//! No capture until the caller has finished Session::accept. A size or
//! session change terminates the connection and requires a fresh handshake.
extern crate alloc;

use self::alloc::vec::Vec;
use super::protocol::{Input, Link, Session};
use anyos_std::{ipc, process, sys};

#[path = "desktop/input.rs"]
mod input;
#[path = "desktop/tiles.rs"]
mod tiles;

type Result<T> = core::result::Result<T, &'static str>;

pub struct Desktop {
    token: u32,
    width: u16,
    height: u16,
    input: input::Devices,
    current: Vec<u32>,
    previous: Vec<u32>,
    damage: Vec<tiles::Rect>,
    refresh: bool,
}

fn check(token: u32) -> Result<()> {
    if process::desktop_session() == Some(token) {
        Ok(())
    } else {
        Err("desktop session changed")
    }
}

impl Desktop {
    pub fn new(token: u32) -> Result<Self> {
        check(token)?;
        // A zero-size probe reports the mode without copying pixels.
        // capture_screen packs each row to width*4 irrespective of pitch.
        let mut mode = [0; 3];
        sys::capture_screen(&mut [], &mut mode);
        let [width, height, _] = mode;
        check(token)?;
        if !(1..=8192).contains(&width) || !(1..=8192).contains(&height) {
            return Err("unsupported desktop dimensions");
        }
        let channel = ipc::evt_chan_create("compositor");
        if channel == 0 || channel == u32::MAX {
            return Err("compositor unavailable");
        }
        Ok(Self {
            token,
            width: width as u16,
            height: height as u16,
            input: input::Devices::new(token, channel),
            current: Vec::new(),
            previous: Vec::new(),
            damage: Vec::new(),
            refresh: true,
        })
    }

    pub fn size(&self) -> (u16, u16) {
        (self.width, self.height)
    }

    pub fn needs_refresh(&self) -> bool {
        self.refresh
    }

    pub fn input(&mut self, event: Input) {
        if check(self.token).is_err() {
            return;
        }
        match event {
            Input::Refresh => self.refresh = true,
            _ => self.input.apply(event, self.width, self.height),
        }
    }

    fn capture(&mut self) -> Result<()> {
        let stride = self.width as usize;
        let count = stride * self.height as usize;
        if self.current.is_empty() {
            self.current
                .try_reserve_exact(count)
                .map_err(|_| "no memory for capture")?;
            self.current.resize(count, 0);
        }
        let mut mode = [0; 3];
        check(self.token)?;
        let ok = sys::capture_screen(&mut self.current, &mut mode);
        check(self.token)?;
        if !ok || mode[0] != self.width as u32 || mode[1] != self.height as u32 {
            return Err("capture failed or display mode changed");
        }

        Ok(())
    }

    pub fn update_video(
        &mut self,
        send: impl FnOnce(&[u32], &[u32], usize, bool) -> Result<()>,
    ) -> Result<bool> {
        self.capture()?;
        if !self.refresh && self.current == self.previous {
            return Ok(false);
        }
        check(self.token)?;
        send(
            &self.current,
            &self.previous,
            self.width as usize,
            self.refresh,
        )?;
        self.advance();
        Ok(true)
    }

    fn advance(&mut self) {
        self.refresh = false;
        // Only a complete update advances the reference. Reuse both buffers.
        core::mem::swap(&mut self.previous, &mut self.current);
    }

    pub fn update(&mut self, session: &mut Session, link: &mut impl Link) -> Result<bool> {
        self.capture()?;
        let stride = self.width as usize;
        self.damage.clear();
        if self.refresh {
            self.damage.push(tiles::Rect {
                x: 0,
                y: 0,
                w: self.width,
                h: self.height,
            });
        } else {
            tiles::changed(&self.previous, &self.current, stride, &mut self.damage)?;
        }
        for r in &self.damage {
            // Link also checks each fragment of a large rectangle.
            check(self.token)?;
            session.send_bitmap(link, &self.current, stride, r.x, r.y, r.w, r.h)?;
        }
        self.advance();
        Ok(!self.damage.is_empty())
    }
}
