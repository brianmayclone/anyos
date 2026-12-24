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

// Large stack frames are probed by a function that must keep all registers.
// The guard page below the stack does the same work. Compilers write its name
// in two ways.
.p2align 4
ENTRY ____chkstk_darwin
    ret
.p2align 4
ENTRY ___chkstk_darwin
    ret

// X0 points to the descriptor of a thread-local variable: function, slot,
// offset. Returns the address in X0 and keeps all other registers but X16
// and X17. The slots are where TPIDRRO_EL0 points.
.p2align 4
ENTRY __tlv_bootstrap
    ldr x17, [x0, #8]
    mrs x16, TPIDRRO_EL0
    and x16, x16, #~7
    ldr x16, [x16, x17, lsl #3]
    cbz x16, 1f
    ldr x17, [x0, #16]
    add x0, x16, x17
    ret
1:  stp x29, x30, [sp, #-16]!
    mov x29, sp
    sub sp, sp, #528
    stp x0, x1, [sp]
    stp x2, x3, [sp, #16]
    stp x4, x5, [sp, #32]
    stp x6, x7, [sp, #48]
    stp x8, x9, [sp, #64]
    stp x10, x11, [sp, #80]
    stp x12, x13, [sp, #96]
    stp x14, x15, [sp, #112]
    stp q0, q1, [sp, #128]
    stp q2, q3, [sp, #160]
    stp q4, q5, [sp, #192]
    stp q6, q7, [sp, #224]
    stp q16, q17, [sp, #256]
    stp q18, q19, [sp, #288]
    stp q20, q21, [sp, #320]
    stp q22, q23, [sp, #352]
    stp q24, q25, [sp, #384]
    stp q26, q27, [sp, #416]
    stp q28, q29, [sp, #448]
    stp q30, q31, [sp, #480]
    mov x0, x17
    bl _mxe_tlv_allocate
    mov x16, x0
    ldp x0, x1, [sp]
    ldp x2, x3, [sp, #16]
    ldp x4, x5, [sp, #32]
    ldp x6, x7, [sp, #48]
    ldp x8, x9, [sp, #64]
    ldp x10, x11, [sp, #80]
    ldp x12, x13, [sp, #96]
    ldp x14, x15, [sp, #112]
    ldp q0, q1, [sp, #128]
    ldp q2, q3, [sp, #160]
    ldp q4, q5, [sp, #192]
    ldp q6, q7, [sp, #224]
    ldp q16, q17, [sp, #256]
    ldp q18, q19, [sp, #288]
    ldp q20, q21, [sp, #320]
    ldp q22, q23, [sp, #352]
    ldp q24, q25, [sp, #384]
    ldp q26, q27, [sp, #416]
    ldp q28, q29, [sp, #448]
    ldp q30, q31, [sp, #480]
    mov sp, x29
    ldp x29, x30, [sp], #16
    ldr x17, [x0, #16]
    add x0, x16, x17
    ret
.subsections_via_symbols
