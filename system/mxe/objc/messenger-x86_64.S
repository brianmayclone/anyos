// Message dispatch. A hit in the cache of the class changes only R10 and R11.
//
// Cache: mask (count - 1) * 16, number of entries, then pairs of selector and
// function. The chain that starts at an index always ends with an empty pair.
.intel_syntax noprefix
.text

#define CACHE 16
#define SUPERCLASS 8

// Finds the method of class R10 for the selector and jumps to it.
.macro DISPATCH selector
    mov r10, [r10 + CACHE]
    mov r11, \selector
    and r11, [r10]
    add r11, r10
1:  cmp [r11 + 16], \selector
    jne 2f
    jmp [r11 + 24]
2:  cmp qword ptr [r11 + 16], 0
    je 3f
    add r11, 16
    jmp 1b
3:
.endm

// The upper 17 bits of an object's first word count its references.
.macro CLASS_OF object
    mov r10, [\object]
    shl r10, 17
    shr r10, 17
.endm

// Calls a C function with all argument registers saved, then jumps to the
// address that it returns. It gets the address of the saved receiver.
.macro SLOW function, receiver, selector
    push rbp
    .cfi_def_cfa_offset 16
    .cfi_offset rbp, -16
    mov rbp, rsp
    .cfi_def_cfa_register rbp
    sub rsp, 208
    movaps [rsp], xmm0
    movaps [rsp + 16], xmm1
    movaps [rsp + 32], xmm2
    movaps [rsp + 48], xmm3
    movaps [rsp + 64], xmm4
    movaps [rsp + 80], xmm5
    movaps [rsp + 96], xmm6
    movaps [rsp + 112], xmm7
    mov [rsp + 128], rax
    mov [rsp + 136], rdi
    mov [rsp + 144], rsi
    mov [rsp + 152], rdx
    mov [rsp + 160], rcx
    mov [rsp + 168], r8
    mov [rsp + 176], r9
    lea rdi, [rsp + \receiver]
    mov rsi, [rsp + \selector]
    mov rdx, r10
    call \function
    mov r11, rax
    movaps xmm0, [rsp]
    movaps xmm1, [rsp + 16]
    movaps xmm2, [rsp + 32]
    movaps xmm3, [rsp + 48]
    movaps xmm4, [rsp + 64]
    movaps xmm5, [rsp + 80]
    movaps xmm6, [rsp + 96]
    movaps xmm7, [rsp + 112]
    mov rax, [rsp + 128]
    mov rdi, [rsp + 136]
    mov rsi, [rsp + 144]
    mov rdx, [rsp + 152]
    mov rcx, [rsp + 160]
    mov r8, [rsp + 168]
    mov r9, [rsp + 176]
    leave
    .cfi_def_cfa rsp, 8
    .cfi_restore rbp
    jmp r11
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

FUNCTION _objc_msgSend
    test rdi, rdi
    jz 9f
    test dil, 1
    jnz 8f
    CLASS_OF rdi
    DISPATCH rsi
    CLASS_OF rdi
    SLOW _mxe_objc_lookup, 136, 144
// A small value, see runtime.h.
8:  mov r11, rdi
    shr r11
    and r11d, 15
    lea r10, [rip + _mxe_small_classes]
    mov r10, [r10 + r11 * 8]
    mov [rsp - 8], r10
    DISPATCH rsi
    jmp Lsuper_miss
9:  xor eax, eax
    xor edx, edx
    xorps xmm0, xmm0
    xorps xmm1, xmm1
    ret
    .cfi_endproc

FUNCTION _objc_msgSend_fpret
    test rdi, rdi
    jnz _objc_msgSend
    fldz
    xor eax, eax
    xor edx, edx
    xorps xmm0, xmm0
    xorps xmm1, xmm1
    ret
    .cfi_endproc

FUNCTION _objc_msgSend_fp2ret
    test rdi, rdi
    jnz _objc_msgSend
    fldz
    fldz
    ret
    .cfi_endproc

// The caller clears the structure if the receiver may be nil.
FUNCTION _objc_msgSend_stret
    test rsi, rsi
    jz 9f
    test sil, 1
    jnz 8f
    CLASS_OF rsi
    DISPATCH rdx
    CLASS_OF rsi
    SLOW _mxe_objc_lookup, 144, 152
// A small value, see runtime.h.
8:  mov r11, rsi
    shr r11
    and r11d, 15
    lea r10, [rip + _mxe_small_classes]
    mov r10, [r10 + r11 * 8]
    mov [rsp - 8], r10
    DISPATCH rdx
    jmp Lsuper_stret_miss
9:  mov rax, rdi
    ret
    .cfi_endproc

// RDI points to the receiver and the class where the search starts.
FUNCTION _objc_msgSendSuper
    mov r10, [rdi + 8]
    mov [rsp - 8], r10
    mov rdi, [rdi]
    DISPATCH rsi
    jmp Lsuper_miss
    .cfi_endproc

// The same with the class whose method is running.
FUNCTION _objc_msgSendSuper2
    mov r10, [rdi + 8]
    mov r10, [r10 + SUPERCLASS]
    mov [rsp - 8], r10
    mov rdi, [rdi]
    DISPATCH rsi
    jmp Lsuper_miss
    .cfi_endproc

FUNCTION _objc_msgSendSuper_stret
    mov r10, [rsi + 8]
    mov [rsp - 8], r10
    mov rsi, [rsi]
    DISPATCH rdx
    jmp Lsuper_stret_miss
    .cfi_endproc

FUNCTION _objc_msgSendSuper2_stret
    mov r10, [rsi + 8]
    mov r10, [r10 + SUPERCLASS]
    mov [rsp - 8], r10
    mov rsi, [rsi]
    DISPATCH rdx
    jmp Lsuper_stret_miss
    .cfi_endproc

// The class was kept below the stack pointer, where signals leave it alone.
Lsuper_miss:
    .cfi_startproc
    mov r10, [rsp - 8]
    SLOW _mxe_objc_lookup, 136, 144
    .cfi_endproc
Lsuper_stret_miss:
    .cfi_startproc
    mov r10, [rsp - 8]
    SLOW _mxe_objc_lookup, 144, 152
    .cfi_endproc

// Stands for a method that does not exist. Another object may take the message.
FUNCTION __objc_msgForward
    SLOW _mxe_objc_forward, 136, 144
    .cfi_endproc
FUNCTION __objc_msgForward_stret
    SLOW _mxe_objc_forward_stret, 144, 152
    .cfi_endproc

.subsections_via_symbols
