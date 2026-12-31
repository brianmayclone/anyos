; SPDX-License-Identifier: MIT
; All transitions here stay at CPL 3. Only the normal WXE syscall enters
; the kernel. Use 32-bit cdecl for the five arguments, zero extend DWORDs
; to the WXE service registers, and preserve the Win32 nonvolatile registers.
bits 32
section .text
global _wxe_call
_wxe_call:
    jmp 0x2b:long_mode
global _wxe_call_wide
_wxe_call_wide:
    jmp 0x2b:long_mode_wide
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
; wxe_call_wide(service, 32-bit a, 64-bit b, 64-bit c, 32-bit d) with the
; upper half of the result in EDX
long_mode_wide:
    mov esp, esp
    mov eax, [rsp + 4]
    mov r10d, [rsp + 8]
    mov rdx, [rsp + 12]
    mov r8, [rsp + 20]
    mov r9d, [rsp + 28]
    syscall
    mov rdx, rax
    shr rdx, 32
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
capture _RtlUnwind@16, _dispatch_unwind

; Both a software exception and a fault can resume an interrupted thread.
; The kernel supplies the same five DWORDs as a RaiseException call.
%macro capture_fx 2
global %1
extern %2
%1:
    pushfd
    pushad
    cld
    mov ebp, esp
    and esp, -16
    sub esp, 512
    ; FXSAVE leaves reserved and software-owned bytes untouched.
    mov edi, esp
    xor eax, eax
    mov ecx, 128
    rep stosd
    fxsave [esp]
    push ebp
    call %2
    add esp, 4
    fxrstor [esp]
    mov esp, ebp
    popad
    popfd
    ret 16

%endmacro
capture_fx _RaiseException@16, _dispatch_raised
capture_fx _Wxe32AccessViolation, _dispatch_access

; Continue at an arbitrary i386 CONTEXT. The frame for IRETD lies directly
; below the new stack pointer, so EFLAGS and EIP change together.
global _wxe_continue
_wxe_continue:
    mov eax, [esp + 8]
    fxrstor [eax]
    mov ebx, [esp + 4]
    mov edx, [ebx + 196] ; Esp
    sub edx, 12
    mov eax, [ebx + 184] ; Eip
    mov [edx], eax
    mov eax, cs
    mov [edx + 4], eax
    mov eax, [ebx + 192] ; EFlags
    mov [edx + 8], eax
    mov edi, [ebx + 156]
    mov esi, [ebx + 160]
    mov ecx, [ebx + 172]
    mov ebp, [ebx + 180]
    mov eax, [ebx + 176]
    mov esp, edx
    push dword [ebx + 168]
    push dword [ebx + 164]
    pop ebx
    pop edx
    iretd

; MSVC's scalar SSE2 calls pass doubles in XMM0 and XMM1, with the
; result in XMM0. The regular i386 cdecl exports return through ST(0).
%macro sse2_math 1
extern _%1
global __libm_sse2_%1_precise
__libm_sse2_%1_precise:
; The universal CRT has the same functions under a shorter name.
global ___libm_sse2_%1
___libm_sse2_%1:
    pushad
    sub esp, 128
    movsd [esp], xmm0
    movsd [esp+8], xmm1
%assign i 1
%rep 7
    movdqu [esp+16*i], xmm%+i
%assign i i+1
%endrep
    call _%1
    fstp qword [esp]
    movsd xmm0, [esp]
%assign i 1
%rep 7
    movdqu xmm%+i, [esp+16*i]
%assign i i+1
%endrep
    add esp, 128
    popad
    ret
%endmacro
sse2_math pow
sse2_math exp
sse2_math log
sse2_math log10
sse2_math sqrt
sse2_math sin
sse2_math cos
sse2_math tan
sse2_math asin
sse2_math acos
sse2_math atan
sse2_math atan2

; Immutable WNDPROC entries. Only replace HWND, preserving the original
; stack, return address and remaining arguments for the stdcall dispatcher.
align 16
extern _wxe_atl_dispatch@16
global _wxe_atl_entries
_wxe_atl_entries:
%assign atl_index 0
%rep 1024
    mov dword [esp+4], atl_index
    jmp near _wxe_atl_dispatch@16
    align 16, db 0xcc
%assign atl_index atl_index+1
%endrep

; MSVC x86 compiler helper. EAX holds the function's exception handler.
; The caller removes this registration in its own epilogue. Its saved
; frame pointer occupies the slot used by the call's return address.
global __EH_prolog
__EH_prolog:
    push dword -1
    push eax
    push dword [fs:0]
    mov eax, [esp+12]
    mov [esp+12], ebp
    lea ebp, [esp+12]
    mov [fs:0], esp
    push eax
    ret

; MSVC _JUMP_BUFFER: EBP EBX EDI ESI ESP EIP, the SEH registration and its
; try level, a cookie and the compiler's unwind function with its data.
global __setjmp3
__setjmp3:
    mov edx, [esp+4]
    mov [edx], ebp
    mov [edx+4], ebx
    mov [edx+8], edi
    mov [edx+12], esi
    mov [edx+16], esp
    mov eax, [esp]
    mov [edx+20], eax
    mov dword [edx+32], 0x56433230
    mov dword [edx+36], 0
    or ecx, -1
    mov eax, [fs:0]
    mov [edx+24], eax
    cmp eax, ecx
    je .level
    cmp dword [esp+8], 0
    je .registered
    mov ecx, [esp+12]
    mov [edx+36], ecx
    cmp dword [esp+8], 1
    jbe .registered
    mov ecx, [esp+16]
    jmp .level
.registered:
    mov ecx, [eax+12]
.level:
    mov [edx+28], ecx
    xor eax, eax
    ret

; Run the handlers of the abandoned frames, then the target frame's own
; unwind function, before restoring the saved registers.
global _longjmp
_longjmp:
    mov ebx, [esp+4]
    mov esi, [esp+8]
    mov eax, [ebx+24]
    cmp eax, [fs:0]
    je .local
    push dword 0
    push dword 0
    push dword 0
    push eax
    call _RtlUnwind@16
.local:
    cmp dword [ebx+24], -1
    je .restore
    mov eax, [ebx+36]
    test eax, eax
    jz .restore
    push ebx
    call eax
    add esp, 4
.restore:
    mov edx, ebx
    mov eax, esi
    test eax, eax
    jnz .value
    inc eax
.value:
    mov ebp, [edx]
    mov ebx, [edx+4]
    mov edi, [edx+8]
    mov esi, [edx+12]
    mov esp, [edx+16]
    add esp, 4
    jmp [edx+20]
