; SPDX-License-Identifier: MIT
; Console entry for the per-user anyOS task scheduler. Preserve the argument
; tail exactly, including embedded quotes in /TR and spaces in /TN.
bits 64
default rel
extern __imp_GetCommandLineW, __imp_ExitProcess
global start
section .text
start:
    sub rsp, 40
    call [__imp_GetCommandLineW]
    mov r10, rax
    xor edx, edx
.scan:
    movzx eax, word [r10]
    test eax, eax
    jz .dispatch
    add r10, 2
    cmp eax, 34
    jne .separator
    xor edx, 1
    jmp .scan
.separator:
    test edx, edx
    jnz .scan
    cmp eax, 32
    ja .scan
.dispatch:
    mov eax, 0x0301
    syscall
    mov ecx, eax
    call [__imp_ExitProcess]
    ud2
