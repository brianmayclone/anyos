// SPDX-License-Identifier: MIT
//! For guests with the test driver tests/drivers/nt/gpusim.c only: programs
//! fill memory of its card, look at that of others, and let the card hang. The
//! commands are those of this driver, so no other card may get them.
use super::{
    engine::{Engine, Error, Outcome, Wish},
    ground::Kernel,
    memory::PAGE,
};
use crate::memory::{address::PhysAddr, physmap};
use alloc::vec::Vec;

const COPY: u32 = 4;
const FILL: u32 = 5;
const HANG: u32 = 7;
/// Until it is stopped
const SLOW: u32 = 8;
const LETTER: u64 = 0x1122_3344_5566_7788;

#[repr(C)]
#[derive(Clone, Copy)]
struct Line {
    kind: u32,
    count: u32,
    a: u64,
    b: u64,
    c: u64,
}

struct Program {
    id: u32,
    context: u32,
    commands: (u32, u64),
}

fn create(engine: &mut Engine<Kernel>, program: u32, pages: u64) -> Result<u32, Error> {
    let private = [pages * PAGE, 1].iter().flat_map(|w| w.to_le_bytes()).collect();
    Ok(engine.add_allocation(program, Wish { private, common: Vec::new() })?.0)
}

/// Where the processor sees memory that is on the card
fn seen(engine: &Engine<Kernel>, id: u32) -> Option<*mut u64> {
    let at = engine.card().segments[0].cpu + engine.place(id)?.offset;
    physmap::phys_to_virt(PhysAddr::new(at)).map(|p| p.cast())
}

fn program(engine: &mut Engine<Kernel>) -> Result<Program, Error> {
    let id = engine.add_program()?;
    let context = engine.add_context(id, 0, &[])?;
    let commands = create(engine, id, 1)?;
    engine.want(id, commands)?;
    let at = engine.map(id, commands, 0, PAGE, 0, false)?;
    Ok(Program { id, context, commands: (commands, at) })
}

fn draw(engine: &mut Engine<Kernel>, p: &Program, line: Line) -> Result<Outcome, Error> {
    let commands = seen(engine, p.commands.0).ok_or(Error::Lost)?;
    unsafe { commands.cast::<Line>().write_volatile(line) };
    let job = engine.submit(p.id, p.context, p.commands.1, size_of::<Line>() as u32, Vec::new())?;
    for _ in 0..8_000 {
        if let Some((_, outcome)) = engine.poll().into_iter().find(|(j, _)| *j == job) {
            return Ok(outcome);
        }
        engine.rest();
    }
    Err(Error::Off)
}

fn check(good: bool, what: &'static str) -> Result<(), &'static str> {
    if good { Ok(()) } else { Err(what) }
}

pub(super) fn run(engine: &mut Engine<Kernel>) {
    match all(engine) {
        Ok(()) => crate::serial_println!("NT display: engine trial passed"),
        Err(why) => crate::serial_println!("NT display: engine trial failed at {}", why),
    }
}

fn all(engine: &mut Engine<Kernel>) -> Result<(), &'static str> {
    for round in 0..2 {
        let one = program(engine).map_err(|_| "the first program")?;
        let two = program(engine).map_err(|_| "the second program")?;
        // More than fits into one copy window of the test driver's buffer
        let (from, to) = (create(engine, one.id, 100), create(engine, one.id, 100));
        let (from, to) = (from.map_err(|_| "an allocation")?, to.map_err(|_| "an allocation")?);
        let bytes = 100 * PAGE;
        let mut at = [0; 2];
        for (at, id) in at.iter_mut().zip([from, to]) {
            engine.want(one.id, id).map_err(|_| "bringing it to the card")?;
            *at = engine.map(one.id, id, 0, bytes, 0, true).map_err(|_| "mapping")?;
        }
        let fill = Line { kind: FILL, count: 100, a: 0, b: at[0], c: LETTER + round };
        let copy = Line { kind: COPY, count: 100, a: at[0], b: at[1], c: 0 };
        check(draw(engine, &one, fill) == Ok(Outcome::Done), "filling")?;
        check(draw(engine, &one, copy) == Ok(Outcome::Done), "copying")?;
        let words = seen(engine, to).ok_or("its place")?;
        let right = |i: usize| unsafe { words.add(i).read_volatile() } == LETTER + round;
        check((0..bytes as usize / 8).all(right), "the content")?;
        check(draw(engine, &two, fill) == Ok(Outcome::Fault(at[0])), "keeping programs apart")?;
        // Long work of one makes room for the memory of the other.
        let slow = Line { kind: SLOW, count: 0, a: 0, b: 0, c: 0 };
        let commands = seen(engine, two.commands.0).ok_or("its commands")?;
        unsafe { commands.cast::<Line>().write_volatile(slow) };
        let submitted = engine.submit(two.id, two.context, two.commands.1, size_of::<Line>() as u32, Vec::new());
        let job = submitted.map_err(|_| "long work")?;
        engine.unmap(one.id, at[1], bytes).map_err(|_| "making room")?;
        let mut ended = Vec::new();
        for _ in 0..100 {
            ended.extend(engine.poll());
            engine.rest();
        }
        check(ended == [(job, Outcome::Done)], "going on with long work")?;
        if round == 0 {
            let hang = Line { kind: HANG, count: 0, a: 0, b: 0, c: 0 };
            check(draw(engine, &one, hang) == Ok(Outcome::Lost), "the reset")?;
            check(engine.want(one.id, from) == Err(Error::Lost), "telling the programs")?;
        }
        engine.remove_program(one.id);
        engine.remove_program(two.id);
    }
    check(!engine.off(), "the end")
}
