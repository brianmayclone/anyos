// Copyright (c) 2026 Mike Strathmann
// SPDX-License-Identifier: MIT

//! `corefs-resize` — resize an offline CoreFS volume inside its partition.
//!
//! ```text
//! corefs-resize --device <id> --capacity <bytes> --new-size <bytes> [--json]
//! ```
//!
//! Use fdisk resize to adjust the partition and filesystem together.

#![no_std]
#![no_main]

use alloc::format;
use alloc::string::String;

use corefs_core::storage::ondisk::layout::BLOCK_SIZE;
use libcorefs_tools::args;
use libcorefs_tools::error::ExitCode;
use libcorefs_tools::report::{JsonBuilder, Report};
use libvolume::{
    guest::{inventory, offline},
    Result,
};

anyos_std::entry!(main);

fn usage() {
    anyos_std::println!(
        "Usage: corefs-resize --device <id> --capacity <bytes> --new-size <bytes> [--json]"
    );
}

struct ResizeReport {
    old_total_blocks: u64,
    new_total_blocks: u64,
    added_blocks: u64,
    new_size_bytes: u64,
}

impl Report for ResizeReport {
    fn summary(&self) -> String {
        format!(
            "resize: {} -> {} blocks ({} added, {} bytes)",
            self.old_total_blocks, self.new_total_blocks, self.added_blocks, self.new_size_bytes
        )
    }
    fn render_text(&self) -> String {
        format!(
            "volume resize\n-----------\n\
             old total blocks : {}\n\
             new total blocks : {}\n\
             added blocks     : {}\n\
             new size bytes   : {}\n",
            self.old_total_blocks, self.new_total_blocks, self.added_blocks, self.new_size_bytes
        )
    }
    fn render_json(&self) -> String {
        let mut b = JsonBuilder::new();
        b.begin_object();
        b.kv_u64("old_total_blocks", self.old_total_blocks);
        b.kv_u64("new_total_blocks", self.new_total_blocks);
        b.kv_u64("added_blocks", self.added_blocks);
        b.kv_u64("new_size_bytes", self.new_size_bytes);
        b.end_object();
        b.finish()
    }
}

fn main() -> u32 {
    let mut buf = [0u8; anyos_std::process::ARGS_MAX];
    let raw = anyos_std::process::args(&mut buf);
    let args = args::parse(raw);

    if args.has("help") {
        usage();
        return ExitCode::Success.as_u32();
    }

    let Some(device_id) = args::parse_device_id(&args) else {
        anyos_std::println!("corefs-resize: missing or invalid --device <id>");
        usage();
        return ExitCode::InvalidArgument.as_u32();
    };
    let Some(capacity) = args::parse_capacity(&args) else {
        anyos_std::println!("corefs-resize: missing or invalid --capacity <bytes>");
        usage();
        return ExitCode::InvalidArgument.as_u32();
    };
    let Some(new_size) = args.get_u64("new-size") else {
        anyos_std::println!("corefs-resize: missing or invalid --new-size <bytes>");
        usage();
        return ExitCode::InvalidArgument.as_u32();
    };
    let json = args::flag_present(&args, "json");

    if new_size % BLOCK_SIZE != 0 {
        anyos_std::println!(
            "corefs-resize: --new-size {} must be a multiple of block size {}",
            new_size,
            BLOCK_SIZE
        );
        return ExitCode::InvalidArgument.as_u32();
    }
    match resize(device_id, capacity, new_size) {
        Ok(report) => {
            libcorefs_tools::report::print_report(&report, json);
            ExitCode::Success.as_u32()
        }
        Err(e) => {
            anyos_std::println!("corefs-resize: {}", e);
            1
        }
    }
}

fn resize(id: u32, capacity: u64, new_size: u64) -> Result<ResizeReport> {
    let d = inventory()?
        .into_iter()
        .find(|d| d.id as u32 == id)
        .ok_or("Device not found.")?;
    let disk = offline(&d)?;
    let index = d.index.ok_or("Choose a CoreFS partition.")?;
    let plan = libvolume::prepare_corefs(&disk, index, capacity, new_size)?;
    plan.apply(&mut offline(&d)?)?;
    Ok(ResizeReport {
        old_total_blocks: capacity / BLOCK_SIZE,
        new_total_blocks: new_size / BLOCK_SIZE,
        added_blocks: new_size.saturating_sub(capacity) / BLOCK_SIZE,
        new_size_bytes: new_size,
    })
}
