// SPDX-License-Identifier: MIT
//! Reads the picture back that an output shows. Only the driver knows its layout,
//! so the card copies it into a new picture with known rows. That is also how a card
//! without a monitor proves that it has drawn.
use super::{
    screen::{Linear, Screen},
    Engine, Ground, Outcome, Result, INVALID,
};
use alloc::vec;

/// In the new picture before the card writes there, so nobody takes an old picture
/// or none at all for a good one
pub const UNTOUCHED: u32 = 0xa5c3_5a3c;

impl<G: Ground> Engine<G> {
    /// All points, one row after the other without gaps. The highest byte of each has
    /// no meaning. Waits for what was drawn before, and for the copy.
    pub fn read_screen(&mut self, screen: &mut Screen<G::Pages>, points: &mut [u32]) -> Result<()> {
        self.program(screen.program)?;
        let (width, height) = (screen.mode.width, screen.mode.height);
        if points.len() != width as usize * height as usize {
            return Err(INVALID);
        }
        self.finish_screen(screen)?;
        let copy = self.add_linear(screen.program, (width, height))?;
        let result = self.fetch(screen, &copy, points);
        self.quiet(screen.program);
        self.close_window(&copy);
        self.drop_allocation(copy.id);
        result
    }

    /// How many points of the picture that the output was given are not as `draw_screen` got
    /// them, and how many have another colour than the first: with none it is black or as good
    /// as that. For two pictures that take turns, while none is on its way. It reads memory of the card, so it says nothing about the signal.
    pub fn wrong_points(&mut self, screen: &mut Screen<G::Pages>) -> Result<(usize, usize)> {
        let (width, height) = (screen.mode.width as usize, screen.mode.height as usize);
        let mut seen = vec![0; width * height];
        screen.turn();
        let read = self.read_screen(screen, &mut seen);
        screen.turn();
        read?;
        let others = seen.iter().filter(|p| (*p ^ seen[0]) & 0xff_ffff != 0).count();
        let (mut wrong, mut row) = (0, vec![0; width]);
        for (y, seen) in seen.chunks_exact(width).enumerate() {
            self.read(&screen.shadow, (0, y), &mut row)?;
            wrong += seen.iter().zip(&row).filter(|(a, b)| (*a ^ *b) & 0xff_ffff != 0).count();
        }
        Ok((wrong, others))
    }

    /// Waits until the card has done all that `draw_screen` gave it.
    pub fn finish_screen(&mut self, screen: &Screen<G::Pages>) -> Result<()> {
        if let Some(job) = screen.job.filter(|job| self.jobs.contains_key(job)) {
            self.wait_for(job)?;
            // Whoever polls still learns of it.
            self.ended.push((job, Outcome::Done));
        }
        Ok(())
    }

    fn fetch(&mut self, screen: &mut Screen<G::Pages>, copy: &Linear, points: &mut [u32]) -> Result<()> {
        let (width, height) = (screen.mode.width, screen.mode.height);
        let row = vec![UNTOUCHED; width as usize];
        for y in 0..height as usize {
            self.write(copy, (0, y), &row)?;
        }
        let whole = [[0, 0, width as i32, height as i32]];
        let before = screen.job;
        self.copy_over(screen, screen.primary, copy.place(), &whole)?;
        // A driver that wrote no commands has copied nothing. The points show it.
        if let Some(job) = screen.job.filter(|job| Some(*job) != before) {
            self.wait_for(job)?;
        }
        for (y, row) in points.chunks_exact_mut(width as usize).enumerate() {
            self.read(copy, (0, y), row)?;
        }
        Ok(())
    }
}
