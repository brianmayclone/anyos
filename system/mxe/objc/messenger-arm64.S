// Message dispatch for ARM64, see messenger-x86_64.S for the cache. A hit
// changes only X9 to X17. Structures come back through X8, so there is one
// entry for all kinds of results.
.text

#define CACHE 16
#define SUPERCLASS 8

// Finds the method of class X16 for the selector X1 and jumps to it.
.macro DISPATCH
    ldr x10, [x16, #CACHE]
    ldr x11, [x10]
    and x11, x11, x1
    add x11, x10, x11
1:  ldp x12, x17, [x11, #16]
    cmp x12, x1
    b.ne 2f
    br x17
2:  cbz x12, 3f
    add x11, x11, #16
    b 1b
3:
.endm

// Calls a C function with all argument registers saved, then jumps to the
// address that it returns. It gets the address of the saved receiver.
.macro SLOW function
    stp x29, x30, [sp, #-16]!
    .cfi_def_cfa_offset 16
    .cfi_offset w30, -8
    .cfi_offset w29, -16
    mov x29, sp
    .cfi_def_cfa w29, 16
    sub sp, sp, #208
    stp q0, q1, [sp]
    stp q2, q3, [sp, #32]
    stp q4, q5, [sp, #64]
    stp q6, q7, [sp, #96]
    stp x0, x1, [sp, #128]
    stp x2, x3, [sp, #144]
    stp x4, x5, [sp, #160]
    stp x6, x7, [sp, #176]
    str x8, [sp, #192]
    add x0, sp, #128
    mov x2, x16
    bl \function
    mov x17, x0
    ldp q0, q1, [sp]
    ldp q2, q3, [sp, #32]
    ldp q4, q5, [sp, #64]
    ldp q6, q7, [sp, #96]
    ldp x0, x1, [sp, #128]
    ldp x2, x3, [sp, #144]
    ldp x4, x5, [sp, #160]
    ldp x6, x7, [sp, #176]
    ldr x8, [sp, #192]
    mov sp, x29
    ldp x29, x30, [sp], #16
    .cfi_def_cfa wsp, 0
    .cfi_restore w30
    .cfi_restore w29
    br x17
.endm

.macro FUNCTION name
    .globl \name
    .p2align 5
\name:
    .cfi_startproc
.endm

// Classes point here before their first message.
.section __DATA,__const
.globl __objc_empty_cache
.p2align 4
__objc_empty_cache:
    .zero 64
.globl __objc_empty_vtable
.set __objc_empty_vtable, 0
.text

// The upper 17 bits of an object's first word count its references.
FUNCTION _objc_msgSend
    cmp x0, #0
    b.le 8f
    ldr x16, [x0]
    and x16, x16, #0xffffffffffff
    DISPATCH
    SLOW _mxe_objc_lookup
// Nil, or a small value, see runtime.h.
8:  b.eq 9f
    ubfx x16, x0, #59, #4
    adrp x17, _mxe_small_classes@PAGE
    add x17, x17, _mxe_small_classes@PAGEOFF
    ldr x16, [x17, x16, lsl #3]
    DISPATCH
    SLOW _mxe_objc_lookup
9:  mov x1, #0
    movi d0, #0
    movi d1, #0
    movi d2, #0
    movi d3, #0
    ret
    .cfi_endproc

// X0 points to the receiver and the class where the search starts.
FUNCTION _objc_msgSendSuper
    ldp x0, x16, [x0]
    DISPATCH
    SLOW _mxe_objc_lookup
    .cfi_endproc

// The same with the class whose method is running.
FUNCTION _objc_msgSendSuper2
    ldp x0, x16, [x0]
    ldr x16, [x16, #SUPERCLASS]
    DISPATCH
    SLOW _mxe_objc_lookup
    .cfi_endproc

// Stands for a method that does not exist. Another object may take the message.
FUNCTION __objc_msgForward
    SLOW _mxe_objc_forward
    .cfi_endproc

// Newer compilers name the register that holds the object.
.macro COUNT register
    .globl _objc_retain_x\register
_objc_retain_x\register:
    mov x0, x\register
    b _objc_retain
    .globl _objc_release_x\register
_objc_release_x\register:
    mov x0, x\register
    b _objc_release
.endm
.irp register, 1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,19,20,21,22,23,24,25,26,27,28
    COUNT \register
.endr

.subsections_via_symbols
