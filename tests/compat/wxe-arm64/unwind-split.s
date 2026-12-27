// SPDX-License-Identifier: MIT
// Keep two distinct return sequences even when the optimizer would merge them.
.text
.globl split
.seh_proc split
split:
    stp x19, x20, [sp, #-32]!
    .seh_save_regp_x x19, 32
    str x30, [sp, #16]
    .seh_save_reg x30, 16
    .seh_endprologue
    cbz x0, second
    nop
    .seh_startepilogue
    ldr x30, [sp, #16]
    .seh_save_reg x30, 16
    ldp x19, x20, [sp], #32
    .seh_save_regp_x x19, 32
    .seh_endepilogue
    ret
second:
    nop
    .seh_startepilogue
    ldr x30, [sp, #16]
    .seh_save_reg x30, 16
    ldp x19, x20, [sp], #32
    .seh_save_regp_x x19, 32
    .seh_endepilogue
    ret
.seh_endproc

// Full 128-bit vector saves exercise save_any_reg_p instead of save_fregp.
.text
.globl quads
.seh_proc quads
quads:
    sub sp, sp, #48
    .seh_stackalloc 48
    stp q8, q9, [sp, #16]
    .seh_save_any_reg_p q8, 16
    .seh_endprologue
    nop
    nop
    .seh_startepilogue
    ldp q8, q9, [sp, #16]
    .seh_save_any_reg_p q8, 16
    add sp, sp, #48
    .seh_stackalloc 48
    .seh_endepilogue
    ret
.seh_endproc
