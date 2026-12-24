; SPDX-License-Identifier: MIT
; Entries of interpreted COM proxies. The format string of the method tells
; how many bytes of arguments the callee has to pop.
bits 32
extern _wxe_ndr_stubless@12
section .text align=16
; Method n of a proxy starts at wxe_ndr_thunks + 16 * (n - 3).
global _wxe_ndr_thunks
_wxe_ndr_thunks:
%assign method 3
%rep 509
align 16
    mov eax, method
    jmp stubless
%assign method method+1
%endrep
align 16
stubless:
    push ecx            ; receives the size of the arguments
    mov edx, esp
    lea ecx, [esp + 8]
    push edx
    push eax
    push ecx
    call _wxe_ndr_stubless@12
    pop ecx
    pop edx
    add esp, ecx
    jmp edx
