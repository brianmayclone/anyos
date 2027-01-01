// SPDX-License-Identifier: MIT
//! Test pictures one after the other, for somebody who watches the monitor, only with the
//! feature `display-stages-test`. The log cannot tell whether a monitor shows anything: a
//! driver reports pictures that nobody sees. Each stage has a colour and as many white bars
//! as its number. The desktop follows.
use super::super::context;
use super::{
    adapter::Adapter,
    output::Output,
    present::{Picture, Rect},
    vidpn,
};
use alloc::{string::String, vec::Vec};
use core::sync::atomic::Ordering;

const STAGE_MS: u64 = 20_000;

fn now() -> u64 {
    crate::arch::x86::pit::elapsed_100ns() / 10_000
}
fn pause(ms: u32) {
    context::outside(|| context::pause(ms));
}

/// A grey frame, `stage` white bars, and a yellow mark that moves with `step`
fn paint(points: &mut [u32], (width, height): (usize, usize), stage: usize, color: u32, step: usize) {
    let (bar, mark) = (width / 20, step * 8 % (width - 80));
    for (i, point) in points.iter_mut().enumerate() {
        let (x, y) = (i % width, i / width);
        let edge = x < 16 || y < 16 || x >= width - 16 || y >= height - 16;
        let bars = (height / 4..height / 2).contains(&y) && x / bar % 2 == 1 && x / bar / 2 < stage;
        let marked = (height * 3 / 4..height * 3 / 4 + 80).contains(&y) && (mark..mark + 80).contains(&x);
        *point = 0xff00_0000 | if marked { 0xff_ff00 } else if bars { 0xff_ffff } else if edge { 0x80_8080 } else { color };
    }
}

/// Shows one stage. `moves`: two pictures take turns, else the one on the monitor stays.
fn stage(a: &Adapter, screen: &Output, number: usize, color: u32, moves: bool) -> Result<(), String> {
    let size = (screen.width as usize, screen.height as usize);
    let all: [Rect; 1] = [[0, 0, screen.width as i32, screen.height as i32]];
    let mut points = Vec::new();
    points.try_reserve_exact(size.0 * size.1).map_err(|_| "not enough memory")?;
    points.resize(size.0 * size.1, 0u32);
    let clock = &a.reports.1;
    let (began, beats) = (now(), clock.beats());
    let mut count = 0;
    while now() - began < STAGE_MS {
        if (count == 0 || moves) && screen.step(a)? {
            paint(&mut points, size, number, color, count);
            screen.show(a, &Picture { points: &points, width: screen.width, height: screen.height }, &all)?;
            count += 1;
        }
        pause(if moves { 1 } else { 20 });
    }
    // The last one is out of the way of the next stage.
    while !screen.step(a)? {
        pause(1);
    }
    let passed = (now() - began).max(1);
    crate::serial_println!(
        "NT display: stage {} of {}x{} ends, {} pictures, {} turns of the output in {} ms, number {}",
        number, size.0, size.1, count, clock.beats().wrapping_sub(beats), passed, clock.shown()
    );
    Ok(())
}

pub(super) fn run(a: &Adapter, output: u32, wanted: (u32, u32)) -> Result<(), String> {
    const RED: u32 = 0x90_1010;
    const GREEN: u32 = 0x10_7010;
    const BLUE: u32 = 0x10_10a0;
    const VIOLET: u32 = 0x70_1080;
    let small = Output::start(a, 0, output, (1280, 800))?;
    stage(a, &small, 1, RED, false)?;
    // The modes of before stay, the driver may still look at them.
    core::mem::forget(small.end(a, false));
    let mut large = Output::start(a, 0, output, wanted)?;
    stage(a, &large, 2, GREEN, false)?;
    large.take_turns(a);
    stage(a, &large, 3, BLUE, true)?;
    core::mem::forget(large.end(a, false));
    vidpn::FASTEST.store(true, Ordering::Release);
    let fast = Output::start(a, 0, output, wanted);
    vidpn::FASTEST.store(false, Ordering::Release);
    let fast = fast?;
    stage(a, &fast, 4, VIOLET, false)?;
    core::mem::forget(fast.end(a, false));
    Ok(())
}
