; SPDX-License-Identifier: MIT
; Entries of interpreted COM proxies, and calls with a described argument list.
bits 64
default rel
extern wxe_ndr_stubless
extern wxe_typelib_call
section .text align=16
; ENTRIES name, handler: method n of a proxy starts at name + 16 * (n - 3). The
; handler gets the arguments, the method and the floating-point registers.
%macro ENTRIES 2
global %1
align 16
%1:
%assign method 3
%rep 509
align 16
    mov eax, method
    jmp %1_common
%assign method method+1
%endrep
align 16
%1_common:
    sub rsp, 72
%1_frame:
    mov [rsp + 80], rcx ; the home area of the caller
    mov [rsp + 88], rdx
    mov [rsp + 96], r8
    mov [rsp + 104], r9
    movq [rsp + 32], xmm0
    movq [rsp + 40], xmm1
    movq [rsp + 48], xmm2
    movq [rsp + 56], xmm3
    lea rcx, [rsp + 80]
    mov edx, eax
    lea r8, [rsp + 32]
    call %2
    add rsp, 72
    ret
%1_end:
%endmacro
ENTRIES wxe_ndr_thunks, wxe_ndr_stubless       ; tables of MIDL
ENTRIES wxe_typelib_thunks, wxe_typelib_call   ; type libraries
; wxe_ndr_invoke(target, words, count): at most 25 words. A value among the
; first four is in both registers, since only the callee knows its type.
global wxe_ndr_invoke
wxe_ndr_invoke:
    sub rsp, 200
.frame:
    mov rax, rcx
    xor r9d, r9d
.copy:
    cmp r9d, r8d
    jae .call
    mov r10, [rdx + r9 * 8]
    mov [rsp + r9 * 8], r10
    inc r9d
    jmp .copy
.call:
    mov rcx, [rsp]
    mov rdx, [rsp + 8]
    mov r8, [rsp + 16]
    mov r9, [rsp + 24]
    movq xmm0, rcx
    movq xmm1, rdx
    movq xmm2, r8
    movq xmm3, r9
    call rax
    add rsp, 200
    ret
.end:

section .xdata rdata align=8
stubless_info:
    db 1, wxe_ndr_thunks_frame - wxe_ndr_thunks_common, 1, 0
    db wxe_ndr_thunks_frame - wxe_ndr_thunks_common, 0x82 ; UWOP_ALLOC_SMALL 72
    dw 0
invoke_info:
    db 1, wxe_ndr_invoke.frame - wxe_ndr_invoke, 2, 0
    db wxe_ndr_invoke.frame - wxe_ndr_invoke, 0x01 ; UWOP_ALLOC_LARGE
    dw 200 / 8
section .pdata rdata align=4
    dd wxe_ndr_thunks_common wrt ..imagebase, wxe_ndr_thunks_end wrt ..imagebase, stubless_info wrt ..imagebase
    dd wxe_typelib_thunks_common wrt ..imagebase, wxe_typelib_thunks_end wrt ..imagebase, stubless_info wrt ..imagebase
    dd wxe_ndr_invoke wrt ..imagebase, wxe_ndr_invoke.end wrt ..imagebase, invoke_info wrt ..imagebase
