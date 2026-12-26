/*
 * Copyright (c) 2024-2026 Christian Moeller
 * SPDX-License-Identifier: MIT
 *
 * libc64 — x86_64 C runtime entry point.
 * Called by kernel via iret to Ring 3. Calls __libc_start_main
 * which parses args and invokes main(argc, argv).
 */

.section .text
.global _start
_start:
    /* Clear frame pointer for backtraces */
    xorq %rbp, %rbp
    /* The kernel enters as if by a call, 8 bytes off. The ABI wants 16 here,
       and compiled code copies with aligned SSE instructions. */
    andq $-16, %rsp
    /* __libc_start_main parses args and calls main(argc, argv) */
    call __libc_start_main
    /* Should not reach here (__libc_start_main calls exit) */
    hlt

/* Mark as not needing executable stack. */
.section .note.GNU-stack,"",@progbits
