// SPDX-License-Identifier: MIT
//! Whether a card with 3D really draws: a picture goes into its memory, the card
//! copies it back into other memory, and every point is compared. Works without a
//! monitor. Runs at each start of the engine, before programs may use it.
use super::{
    engine::{Engine, Error, Mode, Rect, UNTOUCHED},
    ground::Kernel,
    memory, timeline,
};
use crate::arch::x86::pit;
use alloc::{vec, vec::Vec};

/// The second is for cards with little memory.
pub(super) const SIZES: [(u32, u32); 2] = [(1280, 720), (128, 32)];
/// The highest byte of a point has no meaning.
const COLORS: u32 = 0xff_ffff;

/// Another color for every point, and no two rows or pictures alike
fn picture(points: u32, round: u32) -> Vec<u32> {
    (0..points).map(|i| (i ^ round).wrapping_mul(0x9e37_79b1) >> 8).collect()
}

/// Points that are wrong, and those that nobody has written
fn compare(shown: &[u32], wanted: &[u32]) -> (usize, usize) {
    let wrong = shown.iter().zip(wanted).filter(|(a, b)| (*a ^ *b) & COLORS != 0).count();
    (wrong, shown.iter().filter(|p| **p == UNTOUCHED).count())
}

/// The first and the last wrong point, how many rows have one, and how many wrong points are
/// what was there before the picture: whether a copy came too early or to another place
fn whereabouts(shown: &[u32], wanted: &[u32], before: &[u32], width: usize) -> (usize, usize, usize, usize) {
    let wrong = |i: &usize| (shown[*i] ^ wanted[*i]) & COLORS != 0;
    let all = || (0..shown.len()).filter(wrong);
    let (first, last) = (all().next().unwrap_or(0), all().next_back().unwrap_or(0));
    let rows = (0..shown.len() / width).filter(|y| (y * width..(y + 1) * width).any(|i| wrong(&i))).count();
    (first, last, rows, all().filter(|i| (shown[*i] ^ before[*i]) & COLORS == 0).count())
}

/// Draw and compare. `told` names each picture in the log.
pub(super) fn draw(
    engine: &mut Engine<Kernel>, (width, height): (u32, u32), told: bool,
) -> Result<bool, (&'static str, Error)> {
    let mode = Mode { width, height, refresh: (60, 1), source: 0, node: engine.picture_node() };
    let mut screen = engine.add_screen(mode).map_err(|why| ("making the picture", why))?;
    let (w, h) = (width as i32, height as i32);
    let mut wanted = vec![0; (width * height) as usize];
    let mut shown = wanted.clone();
    let mut good = true;
    let mut result = Ok(());
    // All of it, then two parts, and the rest has to stay.
    let steps: [&[Rect]; 2] = [&[[0, 0, w, h]], &[[7, 5, w / 2 + 1, h / 2 - 3], [w / 2 + 9, h / 2, w, h]]];
    for (round, parts) in steps.iter().enumerate() {
        let new = picture(width * height, round as u32 * 0x5555);
        let before = wanted.clone();
        for r in *parts {
            for y in r[1]..r[3] {
                let row = (y * w + r[0]) as usize..(y * w + r[2]) as usize;
                wanted[row.clone()].copy_from_slice(&new[row]);
            }
        }
        let start = pit::elapsed_100ns();
        timeline::begins();
        result = engine.draw_screen(&mut screen, &new, parts).map(|_| ()).map_err(|why| ("drawing", why));
        timeline::ours("drawn");
        result = result.and_then(|_| engine.read_screen(&mut screen, &mut shown).map_err(|why| ("reading it back", why)));
        let (wrong, untouched) = compare(&shown, &wanted);
        let slow = (pit::elapsed_100ns() - start) / 10_000 >= timeline::SLOW_MS;
        timeline::ends(result.is_err() || slow || wrong != 0);
        if result.is_err() {
            break;
        }
        if told || wrong != 0 {
            crate::serial_println!(
                "NT display: picture {} of {}x{} read back from the card, {} of {} points wrong, {} untouched, {} ms",
                round + 1, width, height, wrong, wanted.len(), untouched, (pit::elapsed_100ns() - start) / 10_000
            );
        }
        if wrong != 0 {
            let (first, last, rows, old) = whereabouts(&shown, &wanted, &before, width as usize);
            crate::serial_println!(
                "NT display: wrong from row {} point {} to row {} point {}, in {} rows, {} of them as before the picture",
                first as u32 / width, first as u32 % width, last as u32 / width, last as u32 % width, rows, old
            );
            // Is it right a moment later? Then the card had not finished.
            result = engine.read_screen(&mut screen, &mut shown).map_err(|why| ("reading it again", why));
            crate::serial_println!("NT display: read again, {} points wrong", compare(&shown, &wanted).0);
        }
        good &= wrong == 0;
        if result.is_err() {
            break;
        }
    }
    engine.remove_screen(screen);
    // Only its own work has ended here.
    engine.poll();
    result.map(|_| good)
}

/// The smallest work there is: the card empties the page table of a new program and
/// reports that it is done. Until here only the processor has written.
fn first_work(engine: &mut Engine<Kernel>) -> Result<(), Error> {
    let start = pit::elapsed_100ns();
    let program = engine.add_program()?;
    crate::serial_println!(
        "NT display: the card has finished its first work and reported it, {} ms", (pit::elapsed_100ns() - start) / 10_000
    );
    engine.remove_program(program);
    Ok(())
}

pub(super) fn run(engine: &mut Engine<Kernel>) -> bool {
    if let Err(why) = first_work(engine) {
        crate::serial_println!("NT display: the card did not finish its first work, {:?}", why);
        return false;
    }
    let mut result = draw(engine, SIZES[0], true);
    // More than all memory of a card is invalid, not just without room.
    if matches!(result, Err((_, Error::Memory(memory::Error::NoSpace | memory::Error::Invalid)))) {
        result = draw(engine, SIZES[1], true);
    }
    match result {
        Ok(true) => {
            crate::serial_println!("NT display: the card draws, proven by reading its memory");
            true
        }
        Ok(false) => {
            crate::serial_println!("NT display: the card draws wrong points");
            false
        }
        Err((what, why)) => {
            crate::serial_println!("NT display: no picture from the card, {} failed with {:?}", what, why);
            false
        }
    }
}
