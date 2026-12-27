//! Which files the kernel starts as flat programs.

use crate::kunit::{TestCase, TestContext, TestSuite};
use crate::task::loader::is_flat_program;

pub static SUITE: TestSuite = TestSuite {
    name: "task::programs",
    cases: &[
        TestCase { name: "only_programs_start", run: test_only_programs },
    ],
};

fn test_only_programs(ctx: &mut TestContext) {
    // push rax; call main / push rax; mov edx, 1 / push rax; mov rdi, rsp
    for start in [&[0x50, 0xe8, 0x1b, 0, 0, 0, 0x0f, 0x0b][..], &[0x50, 0xba, 1, 0, 0, 0], &[0x50, 0x48, 0x89, 0xe7, 0]] {
        ctx.expect_true(is_flat_program(start), "a program starts");
    }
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
