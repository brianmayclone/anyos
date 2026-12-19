; SPDX-License-Identifier: MIT
; The linker declares the sibling Action.dll as a normal dependency.
; The MSI runtime resolves the requested export after process attachment.
bits 32
extern __imp__WxeMsiActionHost
extern __imp__ExitProcess
global _entry
section .text
_entry:
    call [__imp__WxeMsiActionHost]
    push eax
    call [__imp__ExitProcess]
    ud2
