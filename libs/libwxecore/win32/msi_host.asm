; SPDX-License-Identifier: MIT
; The linker declares the sibling Action.dll as a normal dependency.
; The MSI runtime resolves the requested export after process attachment.
global entry, _entry
section .text
%ifidn __OUTPUT_FORMAT__, win64
bits 64
extern __imp_WxeMsiActionHost
extern __imp_ExitProcess
entry:
    sub rsp, 40
    call [rel __imp_WxeMsiActionHost]
    mov ecx, eax
    call [rel __imp_ExitProcess]
_entry:
    ud2
%else
bits 32
extern __imp__WxeMsiActionHost
extern __imp__ExitProcess
_entry:
    call [__imp__WxeMsiActionHost]
    push eax
    call [__imp__ExitProcess]
entry:
    ud2
%endif
