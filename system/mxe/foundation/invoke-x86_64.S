// Calls a function with the arguments of an NSInvocation, and turns a message
// without a method into one. The offsets are those of `Frame` in object.m.
.intel_syntax noprefix
.text
.set STACK, 184
.set WORDS, 192
.set RAX_, 200
.set RDX_, 208
.set XMM_, 216
.set X87_, 256
.set WANTS, 272
.set FUNCTION, 280
.set SIZE, 288

.macro LOAD from
    movups xmm0, [\from + 48]
    movups xmm1, [\from + 64]
    movups xmm2, [\from + 80]
    movups xmm3, [\from + 96]
    movups xmm4, [\from + 112]
    movups xmm5, [\from + 128]
    movups xmm6, [\from + 144]
    movups xmm7, [\from + 160]
.endm

.globl __MXEInvoke
.p2align 4
__MXEInvoke:
    .cfi_startproc
    push rbp
    .cfi_def_cfa_offset 16
    .cfi_offset rbp, -16
    mov rbp, rsp
    .cfi_def_cfa_register rbp
    push rbx
    push r12
    .cfi_offset rbx, -24
    .cfi_offset r12, -32
    mov rbx, rdi
    mov rcx, [rbx + WORDS]
    lea rax, [rcx * 8 + 15]
    and rax, -16
    sub rsp, rax
    mov rsi, [rbx + STACK]
    mov rdi, rsp
    cld
    rep movsq
    LOAD rbx
    mov rdi, [rbx]
    mov rsi, [rbx + 8]
    mov rdx, [rbx + 16]
    mov rcx, [rbx + 24]
    mov r8, [rbx + 32]
    mov r9, [rbx + 40]
    mov eax, 8
    call [rbx + FUNCTION]
    mov [rbx + RAX_], rax
    mov [rbx + RDX_], rdx
    movups [rbx + XMM_], xmm0
    movups [rbx + XMM_ + 16], xmm1
    cmp qword ptr [rbx + WANTS], 0
    je 1f
    fstp tbyte ptr [rbx + X87_]
1:  lea rsp, [rbp - 16]
    pop r12
    pop rbx
    pop rbp
    .cfi_def_cfa rsp, 8
    ret
    .cfi_endproc

.macro FORWARD memory
    .cfi_startproc
    push rbp
    .cfi_def_cfa_offset 16
    .cfi_offset rbp, -16
    mov rbp, rsp
    .cfi_def_cfa_register rbp
    sub rsp, SIZE
    mov [rsp], rdi
    mov [rsp + 8], rsi
    mov [rsp + 16], rdx
    mov [rsp + 24], rcx
    mov [rsp + 32], r8
    mov [rsp + 40], r9
    movups [rsp + 48], xmm0
    movups [rsp + 64], xmm1
    movups [rsp + 80], xmm2
    movups [rsp + 96], xmm3
    movups [rsp + 112], xmm4
    movups [rsp + 128], xmm5
    movups [rsp + 144], xmm6
    movups [rsp + 160], xmm7
    lea rax, [rbp + 16]
    mov [rsp + STACK], rax
    mov rdi, rsp
    mov esi, \memory
    call __MXEForward
    cmp qword ptr [rsp + WANTS], 0
    je 1f
    fld tbyte ptr [rsp + X87_]
1:  mov rax, [rsp + RAX_]
    mov rdx, [rsp + RDX_]
    movups xmm0, [rsp + XMM_]
    movups xmm1, [rsp + XMM_ + 16]
    leave
    .cfi_def_cfa rsp, 8
    ret
    .cfi_endproc
.endm
.globl __MXEForwardEntry
.p2align 4
__MXEForwardEntry:
    FORWARD 0
.globl __MXEForwardEntryStret
.p2align 4
__MXEForwardEntryStret:
    FORWARD 1
.subsections_via_symbols
