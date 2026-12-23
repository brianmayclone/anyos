; SPDX-License-Identifier: MIT
; Capture a complete AMD64 caller context before entering C. All dispatch
; happens on the calling thread's user stack, including the final transfer.
bits 64
default rel
section .text
extern wxe_dispatch_exception

%macro save_context 1
    mov [rcx + 120], rax
    mov [rcx + 128], rcx
    mov [rcx + 136], rdx
    mov [rcx + 144], rbx
    lea rax, [rsp + %1 + 16]
    mov [rcx + 152], rax
    mov [rcx + 160], rbp
    mov [rcx + 168], rsi
    mov [rcx + 176], rdi
    mov [rcx + 184], r8
    mov [rcx + 192], r9
    mov [rcx + 200], r10
    mov [rcx + 208], r11
    mov [rcx + 216], r12
    mov [rcx + 224], r13
    mov [rcx + 232], r14
    mov [rcx + 240], r15
    mov rax, [rsp + %1 + 8]
    mov [rcx + 248], rax
    mov dword [rcx + 48], 0x10000f
    stmxcsr [rcx + 52]
    mov [rcx + 56], cs
    mov [rcx + 58], ds
    mov [rcx + 60], es
    mov [rcx + 62], fs
    mov [rcx + 64], gs
    mov [rcx + 66], ss
    mov eax, [rsp + %1]
    mov [rcx + 68], eax
    fxsave64 [rcx + 256]
%endmacro

global RtlCaptureContext
RtlCaptureContext:
    pushfq
    save_context 0
    popfq
    ret

; The Win64 CONTEXT structure is 1232 bytes aligned to 16. The shadow
; space below it is also used to preserve RCX before calling the dispatcher.
%macro entry 2
global %1
%1:
    pushfq
    sub rsp, 1264
    mov [rsp], rcx
    lea rcx, [rsp + 32]
    save_context 1264
    mov rax, [rsp]
    mov [rcx + 128], rax
    mov edx, %2
    jmp dispatch
%endmacro

entry RaiseException, 0
entry _CxxThrowException, 1
entry RtlRaiseException, 2

; Return to the suspended dispatcher after an active language handler
; has completed the second pass of RtlUnwindEx.
global wxe_resume_dispatch
wxe_resume_dispatch:
    mov r11, rcx
    jmp restore

; Expose an exact return PC and stack boundary for nested exceptions
; thrown by a consolidation callback. Its logical caller is the target
; frame, not the suspended exception dispatcher.
global wxe_consolidate
global wxe_consolidate_return
wxe_consolidate:
    sub rsp, 40
    mov [r8], rsp
    mov rax, rcx
    mov rcx, rdx
    call rax
wxe_consolidate_return:
    add rsp, 40
    ret

; The kernel enters here after a processor exception. Every general register
; still belongs to the interrupted code. RSP is aligned and points to RIP,
; RFLAGS and RSP of that code, followed by the exception code, the parameter
; count and two parameters.
extern wxe_dispatch_fault
global KiUserExceptionDispatcher
KiUserExceptionDispatcher:
    sub rsp, 1232
    mov [rsp + 120], rax
    mov [rsp + 128], rcx
    mov [rsp + 136], rdx
    mov [rsp + 144], rbx
    mov [rsp + 160], rbp
    mov [rsp + 168], rsi
    mov [rsp + 176], rdi
    mov [rsp + 184], r8
    mov [rsp + 192], r9
    mov [rsp + 200], r10
    mov [rsp + 208], r11
    mov [rsp + 216], r12
    mov [rsp + 224], r13
    mov [rsp + 232], r14
    mov [rsp + 240], r15
    mov rax, [rsp + 1232]
    mov [rsp + 248], rax
    mov eax, [rsp + 1240]
    mov [rsp + 68], eax
    mov rax, [rsp + 1248]
    mov [rsp + 152], rax
    mov dword [rsp + 48], 0x10000f
    stmxcsr [rsp + 52]
    mov [rsp + 56], cs
    mov [rsp + 58], ds
    mov [rsp + 60], es
    mov [rsp + 62], fs
    mov [rsp + 64], gs
    mov [rsp + 66], ss
    fxsave64 [rsp + 256]
    ; Handlers start with every floating-point exception masked.
    fninit
    ldmxcsr [masked]
    mov rbp, rsp
    ; CONTEXT holds the legacy state only. Keep the upper halves of the
    ; vector registers here for a handler that continues execution.
    xor r12d, r12d
    mov eax, 1
    xor ecx, ecx
    cpuid
    bt ecx, 27
    jnc .dispatch
    xor ecx, ecx
    xgetbv
    and eax, 0xe4
    jz .dispatch
    mov r12d, eax
    mov ecx, 832
    mov edx, 2688
    test eax, 0xe0
    cmovnz ecx, edx
    sub rsp, rcx
    and rsp, -64
    mov r13, rsp
    xor eax, eax
    mov ecx, 8
    lea rdi, [r13 + 512]
    rep stosq
    mov eax, r12d
    xor edx, edx
    xsave64 [r13]
.dispatch:
    sub rsp, 32
    mov rcx, rbp
    lea rdx, [rbp + 1232]
    call wxe_dispatch_fault
    test r12d, r12d
    jz .resume
    mov eax, r12d
    xor edx, edx
    xrstor64 [r13]
.resume:
    mov r11, rbp
    jmp restore
align 4
masked: dd 0x1f80

; void RtlRestoreContext(CONTEXT *, EXCEPTION_RECORD *)
extern wxe_restore_consolidated
extern wxe_abandon_dispatch
global RtlRestoreContext
RtlRestoreContext:
    test rdx, rdx
    jz .plain
    cmp dword [rdx], 0x80000029 ; STATUS_UNWIND_CONSOLIDATE
    je wxe_restore_consolidated
.plain:
    ; The caller may leave an exception handler for good this way.
    sub rsp, 40
    mov [rsp + 32], rcx
    mov rcx, [rcx + 152]
    call wxe_abandon_dispatch
    mov rcx, [rsp + 32]
    add rsp, 40
    mov r11, rcx
    test byte [rcx + 48], 8 ; CONTEXT_FLOATING_POINT
    jnz restore
    jmp restore_integer

dispatch:
    call wxe_dispatch_exception
    lea r11, [rsp + 32]
restore:
    fxrstor64 [r11 + 256]
    ldmxcsr [r11 + 52]
restore_integer:
    ; Leave RSP, RFLAGS and RIP to one instruction. Nothing is written to the
    ; target stack, and a requested single step ends after the target.
    mov eax, ss
    push rax
    push qword [r11 + 152]
    mov eax, [r11 + 68]
    push rax
    mov eax, cs
    push rax
    push qword [r11 + 248]
    mov rax, [r11 + 120]
    mov rcx, [r11 + 128]
    mov rdx, [r11 + 136]
    mov rbx, [r11 + 144]
    mov rbp, [r11 + 160]
    mov rsi, [r11 + 168]
    mov rdi, [r11 + 176]
    mov r8,  [r11 + 184]
    mov r9,  [r11 + 192]
    mov r10, [r11 + 200]
    mov r12, [r11 + 216]
    mov r13, [r11 + 224]
    mov r14, [r11 + 232]
    mov r15, [r11 + 240]
    mov r11, [r11 + 208]
    iretq
