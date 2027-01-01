// SPDX-License-Identifier: MIT
//! Writes down what a driver with 3D says about its card, before the engine uses
//! or refuses it. Without this nobody could tell why a card is refused.
use super::{
    abi_full::Place,
    engine::Ground,
    memory::abi::{query, Level, MmuCaps, PhysicalAdapter, Query, Segment, Segments},
};
use alloc::{string::String, vec};
use core::{
    fmt::Write,
    mem::{align_of, size_of},
};

const MOST_SEGMENTS: u32 = 32;
const MOST_LEVELS: u32 = 6;

pub(super) fn write(ground: &impl Ground, adapter: u64) {
    let mmu: MmuCaps = ask(ground, adapter, "MMU", query::GPU_MMU_CAPS, 0, Words::new());
    let about: Segments = ask(ground, adapter, "segments", query::SEGMENTS, 0, Words::new());
    let stride = if about.stride == 0 { size_of::<Segment>() as u64 } else { about.stride };
    if (1..=MOST_SEGMENTS).contains(&about.count) && (8..=4096).contains(&stride) && stride % 8 == 0 {
        // With room behind it, because the stride may be a misunderstanding.
        let room = about.count as usize * (stride as usize).max(size_of::<Segment>());
        let mut list = vec![0u64; room / 8 + 32];
        let mut again = Words::new();
        // As the structure lies in memory: number, list, segment and size, size, stride
        (again.0[0], again.0[1], again.0[4]) = (about.count.into(), list.as_mut_ptr() as u64, stride);
        let _: Segments = ask(ground, adapter, "segments with list", query::SEGMENTS, 0, again);
        for (i, words) in list.chunks(stride as usize / 8).take(about.count as usize).enumerate() {
            crate::serial_println!("NT display: segment {}:{}", i + 1, hex(words));
        }
    }
    for index in 0..mmu.levels.min(MOST_LEVELS) {
        let _: Level = ask(ground, adapter, "table level", query::PAGE_TABLE_LEVEL, index, Words::new());
    }
    let _: PhysicalAdapter = ask(ground, adapter, "adapter", query::PHYSICAL_ADAPTER, 0, Words::new());
}

/// Room for every structure here, without gaps that nobody has written
struct Words([u64; 128]);
impl Words {
    fn new() -> Self {
        Self([0; 128])
    }
}

/// `T` is one of the structures above, which only have numbers.
fn ask<T: Copy>(ground: &impl Ground, adapter: u64, name: &str, kind: u32, input: u32, mut output: Words) -> T {
    const { assert!(size_of::<T>() <= size_of::<Words>() && align_of::<T>() <= 8) };
    let question = Query {
        kind,
        input: &input as *const u32 as u64,
        input_bytes: 4,
        output: output.0.as_mut_ptr() as u64,
        output_bytes: size_of::<T>() as u32,
        flags: 0,
        process: 0,
    };
    let status = ground.call(Place::QueryAdapterInfo, adapter, &question as *const Query as u64);
    let words = &output.0[..size_of::<T>().div_ceil(8)];
    crate::serial_println!("NT display: {} {} answers {:#x}:{}", name, input, status, hex(words));
    unsafe { output.0.as_ptr().cast::<T>().read() }
}

fn hex(words: &[u64]) -> String {
    words.iter().fold(String::new(), |mut all, word| {
        let _ = write!(all, " {:x}", word);
        all
    })
}
