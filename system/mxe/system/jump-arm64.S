// setjmp and longjmp have to run on the side whose registers they keep.
// The buffer: X19 to X30, SP, D8 to D15, then whether and which signals.
.text
.macro ENTRY name
    .globl \name
\name:
.endm

.p2align 4
ENTRY __setjmp
    mov w1, #0
    b Lsave
ENTRY _setjmp
    mov w1, #1
ENTRY _sigsetjmp
Lsave:
    stp x19, x20, [x0]
    stp x21, x22, [x0, #16]
    stp x23, x24, [x0, #32]
    stp x25, x26, [x0, #48]
    stp x27, x28, [x0, #64]
    stp x29, x30, [x0, #80]
    mov x9, sp
    str x9, [x0, #96]
    stp d8, d9, [x0, #104]
    stp d10, d11, [x0, #120]
    stp d12, d13, [x0, #136]
    stp d14, d15, [x0, #152]
    str w1, [x0, #168]
    cbz w1, 1f
    stp x29, x30, [sp, #-16]!
    add x2, x0, #172
    mov w0, #1
    mov x1, #0
    bl _sigprocmask
    ldp x29, x30, [sp], #16
1:  mov w0, #0
    ret

.p2align 4
ENTRY __longjmp
ENTRY _longjmp
ENTRY _siglongjmp
    mov x19, x0
    mov w20, w1
    ldr w9, [x0, #168]
    cbz w9, 1f
    add x1, x0, #172
    mov w0, #3
    mov x2, #0
    bl _sigprocmask
1:  mov x0, x19
    mov w1, w20
    ldp x19, x20, [x0]
    ldp x21, x22, [x0, #16]
    ldp x23, x24, [x0, #32]
    ldp x25, x26, [x0, #48]
    ldp x27, x28, [x0, #64]
    ldp x29, x30, [x0, #80]
    ldr x9, [x0, #96]
    mov sp, x9
    ldp d8, d9, [x0, #104]
    ldp d10, d11, [x0, #120]
    ldp d12, d13, [x0, #136]
    ldp d14, d15, [x0, #152]
    cmp w1, #0
    csinc w0, w1, wzr, ne
    ret
.subsections_via_symbols
