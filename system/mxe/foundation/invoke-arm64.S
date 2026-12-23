// Calls a function with the arguments of an NSInvocation, and turns a message
// without a method into one. The offsets are those of `Frame` in object.m.
.text
#define WORDS 72
#define VECTORS 80
#define STACK 208
#define FUNCTION 216
#define SIZE 224

.globl __MXEInvoke
.p2align 4
__MXEInvoke:
    .cfi_startproc
    stp x29, x30, [sp, #-32]!
    .cfi_def_cfa_offset 32
    .cfi_offset w30, -24
    .cfi_offset w29, -32
    str x19, [sp, #16]
    .cfi_offset w19, -16
    mov x29, sp
    .cfi_def_cfa w29, 32
    mov x19, x0
    ldr x9, [x19, #WORDS]
    ldr x10, [x19, #STACK]
    add x11, x9, #1
    and x11, x11, #~1
    sub sp, sp, x11, lsl #3
    mov x11, sp
1:  cbz x9, 2f
    ldr x12, [x10], #8
    str x12, [x11], #8
    sub x9, x9, #1
    b 1b
2:  ldp q0, q1, [x19, #VECTORS]
    ldp q2, q3, [x19, #VECTORS + 32]
    ldp q4, q5, [x19, #VECTORS + 64]
    ldp q6, q7, [x19, #VECTORS + 96]
    ldp x0, x1, [x19]
    ldp x2, x3, [x19, #16]
    ldp x4, x5, [x19, #32]
    ldp x6, x7, [x19, #48]
    ldr x8, [x19, #64]
    ldr x16, [x19, #FUNCTION]
    blr x16
    stp x0, x1, [x19]
    stp q0, q1, [x19, #VECTORS]
    stp q2, q3, [x19, #VECTORS + 32]
    mov sp, x29
    ldr x19, [sp, #16]
    ldp x29, x30, [sp], #32
    .cfi_def_cfa wsp, 0
    ret
    .cfi_endproc

.globl __MXEForwardEntry
.p2align 4
__MXEForwardEntry:
    .cfi_startproc
    stp x29, x30, [sp, #-16]!
    .cfi_def_cfa_offset 16
    .cfi_offset w30, -8
    .cfi_offset w29, -16
    mov x29, sp
    .cfi_def_cfa w29, 16
    sub sp, sp, #SIZE
    stp x0, x1, [sp]
    stp x2, x3, [sp, #16]
    stp x4, x5, [sp, #32]
    stp x6, x7, [sp, #48]
    str x8, [sp, #64]
    stp q0, q1, [sp, #VECTORS]
    stp q2, q3, [sp, #VECTORS + 32]
    stp q4, q5, [sp, #VECTORS + 64]
    stp q6, q7, [sp, #VECTORS + 96]
    add x9, x29, #16
    str x9, [sp, #STACK]
    mov x0, sp
    mov w1, #0
    bl __MXEForward
    ldp x0, x1, [sp]
    ldp q0, q1, [sp, #VECTORS]
    ldp q2, q3, [sp, #VECTORS + 32]
    mov sp, x29
    ldp x29, x30, [sp], #16
    .cfi_def_cfa wsp, 0
    ret
    .cfi_endproc
.subsections_via_symbols
