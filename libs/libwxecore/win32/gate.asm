; SPDX-License-Identifier: MIT
; All transitions here stay at CPL 3. Only the normal WXE syscall enters
; the kernel. Use 32-bit cdecl for the five arguments, zero extend DWORDs
; to the WXE service registers, and preserve the Win32 nonvolatile registers.
bits 32
section .text
global _wxe_call
_wxe_call:
    jmp 0x2b:long_mode
global _wxe_call8
_wxe_call8:
    jmp 0x2b:long_mode8
global _wxe_call12
_wxe_call12:
    jmp 0x2b:long_mode12
bits 64
long_mode:
    mov esp, esp
    mov eax, [rsp + 4]
    mov r10d, [rsp + 8]
    mov edx, [rsp + 12]
    mov r8d, [rsp + 16]
    mov r9d, [rsp + 20]
    syscall
    jmp back

; Place DWORD arguments 5 and up above the return slot and shadow space at
; the same offsets used by x64 WXE stack_arg(). Do not read past argc.
%macro stack_call 1
long_mode%1:
%assign bytes 40+8*(%1-4)
    mov esp, esp
    mov eax, [rsp + 4]
    mov r10d, [rsp + 8]
    mov edx, [rsp + 12]
    mov r8d, [rsp + 16]
    mov r9d, [rsp + 20]
    sub rsp, bytes
%assign i 0
%rep %1-4
    mov ecx, [rsp + bytes + 24 + 4*i]
    mov [rsp + 40 + 8*i], rcx
%assign i i+1
%endrep
    syscall
    add rsp, bytes
    jmp back
%endmacro
stack_call 8
stack_call 12
back:
    push 0x1b
    lea rcx, [rel compat]
    push rcx
    o64 retf
bits 32
compat:
    ret

; Each deferred import has a distinct five-byte call site. The common
; failure path can identify the DLL and symbol without guessing whether
; the caller uses cdecl or stdcall. See loader/windows/pe32.rs.
global _Wxe32Missing
extern _missing_import
_Wxe32Missing:
%rep 4096
    call _missing_import
%endrep

; Capture the caller before a compiler can reuse any registers. The C
; dispatcher describes the state after the stdcall has returned.
%macro capture 2
global %1
extern %2
%1:
    pushfd
    pushad
    cld
    push esp
    call %2
    add esp, 4
    popad
    popfd
    ret 16
%endmacro
capture _RaiseException@16, _dispatch_raised
capture _RtlUnwind@16, _dispatch_unwind
