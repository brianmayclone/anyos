// SPDX-License-Identifier: MIT
// Windows ARM64 CONTEXT layout, as defined in seh.h. X0 is the destination,
// and the caller has already saved the original X0 at offset 8.
.text
.macro snapshot stack_delta
    stp x1,  x2,  [x0, #16]
    stp x3,  x4,  [x0, #32]
    stp x5,  x6,  [x0, #48]
    stp x7,  x8,  [x0, #64]
    stp x9,  x10, [x0, #80]
    stp x11, x12, [x0, #96]
    stp x13, x14, [x0, #112]
    stp x15, x16, [x0, #128]
    stp x17, x18, [x0, #144]
    stp x19, x20, [x0, #160]
    stp x21, x22, [x0, #176]
    stp x23, x24, [x0, #192]
    stp x25, x26, [x0, #208]
    stp x27, x28, [x0, #224]
    stp x29, x30, [x0, #240]
    add x9, sp, #\stack_delta
    stp x9, x30, [x0, #256]     // SP and PC after return
    stp q0,  q1,  [x0, #272]
    stp q2,  q3,  [x0, #304]
    stp q4,  q5,  [x0, #336]
    stp q6,  q7,  [x0, #368]
    stp q8,  q9,  [x0, #400]
    stp q10, q11, [x0, #432]
    stp q12, q13, [x0, #464]
    stp q14, q15, [x0, #496]
    stp q16, q17, [x0, #528]
    stp q18, q19, [x0, #560]
    stp q20, q21, [x0, #592]
    stp q22, q23, [x0, #624]
    stp q24, q25, [x0, #656]
    stp q26, q27, [x0, #688]
    stp q28, q29, [x0, #720]
    stp q30, q31, [x0, #752]
    mrs x9, fpcr
    mrs x10, fpsr
    str w9, [x0, #784]
    str w10, [x0, #788]
    mov w9, #7
    movk w9, #0x40, lsl #16     // CONTEXT_ARM64 | CONTROL | INTEGER | FLOATING_POINT
    mrs x10, nzcv
    stp w9, w10, [x0]
    // Debug registers are privileged. Do not advertise them or leak stale bytes.
    add x9, x0, #792
    stp xzr, xzr, [x9]
    stp xzr, xzr, [x9, #16]
    stp xzr, xzr, [x9, #32]
    stp xzr, xzr, [x9, #48]
    stp xzr, xzr, [x9, #64]
    stp xzr, xzr, [x9, #80]
    stp xzr, xzr, [x9, #96]
    str xzr, [x9, #112]
.endm

.p2align 2
.globl RtlCaptureContext
RtlCaptureContext:
    str x0, [x0, #8]
    snapshot 0
    ret

.p2align 2
.globl RtlRaiseException
RtlRaiseException:
.seh_proc RtlRaiseException
    sub sp, sp, #912
    .seh_stackalloc 912
    stp x29, x30, [sp, #240]
    .seh_save_fplr 240
    .seh_endprologue
    str x0, [sp, #8]
    mov x0, sp
    snapshot 912
    mov x1, sp
    ldr x0, [sp, #8]
    str x30, [x0, #16]          // ExceptionAddress
    bl wxe_raise
    brk #0
.seh_endproc

// U64 wxe_funclet(void *arg, void *parent_fp, void *target, Context *ctx, U64 *callback_sp)
// Filters receive ExceptionPointers in X0. Termination handlers receive
// AbnormalTermination there. Both use X1 to address the caller's locals.
// Keep our own SP and X18 throughout the callback.
.p2align 2
.globl wxe_funclet
wxe_funclet:
.seh_proc wxe_funclet
    stp x19, x20, [sp, #-160]!
    .seh_save_regp_x x19, 160
    stp x21, x22, [sp, #16]
    .seh_save_regp x21, 16
    stp x23, x24, [sp, #32]
    .seh_save_regp x23, 32
    stp x25, x26, [sp, #48]
    .seh_save_regp x25, 48
    stp x27, x28, [sp, #64]
    .seh_save_regp x27, 64
    stp x29, x30, [sp, #80]
    .seh_save_fplr 80
    stp d8, d9, [sp, #96]
    .seh_save_fregp d8, 96
    stp d10, d11, [sp, #112]
    .seh_save_fregp d10, 112
    stp d12, d13, [sp, #128]
    .seh_save_fregp d12, 128
    stp d14, d15, [sp, #144]
    .seh_save_fregp d14, 144
    .seh_endprologue
    ldp x19, x20, [x3, #160]
    ldp x21, x22, [x3, #176]
    ldp x23, x24, [x3, #192]
    ldp x25, x26, [x3, #208]
    ldp x27, x28, [x3, #224]
    ldr x29, [x3, #240]
    ldp q8, q9, [x3, #400]
    ldp q10, q11, [x3, #432]
    ldp q12, q13, [x3, #464]
    ldp q14, q15, [x3, #496]
    cbz x4, 1f
    mov x9, sp
    str x9, [x4]
1:  blr x2
.globl wxe_funclet_return
wxe_funclet_return:
    .seh_startepilogue
    ldp d14, d15, [sp, #144]
    .seh_save_fregp d14, 144
    ldp d12, d13, [sp, #128]
    .seh_save_fregp d12, 128
    ldp d10, d11, [sp, #112]
    .seh_save_fregp d10, 112
    ldp d8, d9, [sp, #96]
    .seh_save_fregp d8, 96
    ldp x29, x30, [sp, #80]
    .seh_save_fplr 80
    ldp x27, x28, [sp, #64]
    .seh_save_regp x27, 64
    ldp x25, x26, [sp, #48]
    .seh_save_regp x25, 48
    ldp x23, x24, [sp, #32]
    .seh_save_regp x23, 32
    ldp x21, x22, [sp, #16]
    .seh_save_regp x21, 16
    ldp x19, x20, [sp], #160
    .seh_save_regp_x x19, 160
    .seh_endepilogue
    ret
.seh_endproc
