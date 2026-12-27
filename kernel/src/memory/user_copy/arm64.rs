// `user_copy` for ARM64.

core::arch::global_asm!(
    // user_copy(to: x0, from: x1, n: x2) -> 0 when done
    // Uses no stack: a fault at any instruction continues at user_copy_failed.
    ".global user_copy, user_copy_end",
    "user_copy:",
    "2: cmp x2, #16",
    "b.lo 3f",
    "ldp x3, x4, [x1], #16",
    "stp x3, x4, [x0], #16",
    "sub x2, x2, #16",
    "b 2b",
    "3: cbz x2, 4f",
    "ldrb w3, [x1], #1",
    "strb w3, [x0], #1",
    "sub x2, x2, #1",
    "b 3b",
    "4: mov w0, #0",
    "ret",
    "user_copy_end:",
    "mov w0, #1",
    "ret",
);
