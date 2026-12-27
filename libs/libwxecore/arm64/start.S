// SPDX-License-Identifier: MIT
// First instructions of a process or thread. The kernel leaves four values at
// SP, the C function BODY gets them in X0 to X3 and does not return. A zero
// return address ends every walk over the stack here.
.text
.p2align 4
.globl NAME
NAME:
.seh_proc NAME
    mov x29, xzr
    .seh_nop
    mov x30, xzr
    .seh_nop
    stp x29, x30, [sp, #-16]!
    .seh_save_fplr_x 16
    mov x29, sp
    .seh_set_fp
    .seh_endprologue
    ldp x0, x1, [sp, #16]
    ldp x2, x3, [sp, #32]
    bl BODY
    brk #0xf003
.seh_endproc
