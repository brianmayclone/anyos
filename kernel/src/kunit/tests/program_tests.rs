//! Which files the kernel starts as flat programs.

use crate::kunit::{TestCase, TestContext, TestSuite};
use crate::task::loader::{is_flat_program, Parts};

pub static SUITE: TestSuite = TestSuite {
    name: "task::programs",
    cases: &[
        TestCase { name: "only_programs_start", run: test_only_programs },
        TestCase { name: "code_is_protected", run: test_parts },
    ],
};

/// push rax; call main / push rax; mov edx, 1 / push rax; mov rdi, rsp
const X86_64: [&[u8]; 3] = [
    &[0x50, 0xe8, 0x1b, 0, 0, 0, 0x0f, 0x0b],
    &[0x50, 0xba, 1, 0, 0, 0],
    &[0x50, 0x48, 0x89, 0xe7, 0],
];
/// mov x9, sp; and sp, x9, #-16; then a branch: near, far, backwards
const ARM64: [&[u8]; 3] = [
    &[0xe9, 0x03, 0x00, 0x91, 0x3f, 0xed, 0x7c, 0x92, 0x1e, 0x00, 0x00, 0x14],
    &[0xe9, 0x03, 0x00, 0x91, 0x3f, 0xed, 0x7c, 0x92, 0x00, 0x00, 0x10, 0x15],
    &[0xe9, 0x03, 0x00, 0x91, 0x3f, 0xed, 0x7c, 0x92, 0xf0, 0xff, 0xff, 0x17],
];

fn test_only_programs(ctx: &mut TestContext) {
    let (own, other) = if cfg!(target_arch = "aarch64") { (ARM64, X86_64) } else { (X86_64, ARM64) };
    for start in own {
        ctx.expect_true(is_flat_program(start), "a program starts");
    }
    for start in other {
        ctx.expect_false(is_flat_program(start), "a program of the other architecture");
    }
    ctx.expect_false(is_flat_program(&ARM64[0][..8]), "a program without its branch");
    for (file, what) in [
        (&b""[..], "an empty file"),
        (b"P", "one letter"),
        (b"#!/bin/sh\necho hello\n", "a script"),
        (b"Please read this first.\n", "text"),
        ("P\u{e9}rou et \u{800}".as_bytes(), "text with accents"),
        (b"PHP and more text", "text that begins like an instruction"),
        (b"PK\x03\x04\x14\x00\x00\x00", "an archive"),
        (b"P6\n4 4\n255\n\x00\x00\x00", "a picture"),
        (b"MZ\x90\x00\x03\x00\x00\x00", "a Windows program"),
        (b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR", "a PNG picture"),
        (&[0; 64], "zeros"),
    ] {
        ctx.expect_false(is_flat_program(file), what);
    }
}

fn test_parts(ctx: &mut TestContext) {
    let file = |constants: u32, data: u32| {
        let mut end = [7u8; 40];
        end[24..28].copy_from_slice(&constants.to_le_bytes());
        end[28..32].copy_from_slice(&data.to_le_bytes());
        end[32..].copy_from_slice(b"anyPARTS");
        end
    };
    let parts = Parts::read(&file(3, 5), 9);
    for (page, write, run) in [(0, false, true), (2, false, true), (3, false, false), (4, false, false), (5, true, false), (8, true, false)] {
        ctx.expect_true(parts.rights(page) == (write, run), "code, constants and data");
    }
    ctx.expect_true(Parts::read(&file(4, 9), 9) != Parts::NONE, "a program without data");
    for (end, what) in [(file(0, 5), "no code"), (file(6, 5), "data before the constants"), (file(3, 10), "data behind the end")] {
        ctx.expect_true(Parts::read(&end, 9) == Parts::NONE, what);
    }
    for end in [&[0u8; 40][..], b"anyPARTS", b""] {
        ctx.expect_true(Parts::read(end, 9).rights(4) == (true, true), "an earlier program runs as before");
    }
}
