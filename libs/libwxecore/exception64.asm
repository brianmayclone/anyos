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

; A function with a large frame calls this first. RAX holds the size of the
; frame. Every page is touched in order, so that the stack can grow. No register
; changes, and the caller moves RSP by itself.
global __chkstk
__chkstk:
    push rcx
    push rax
.pushed:
    lea rcx, [rsp + 24]
    cmp rax, 4096
    jb .last
.page:
    sub rcx, 4096
    or byte [rcx], 0
    sub rax, 4096
    cmp rax, 4096
    jae .page
.last:
    sub rcx, rax
    or byte [rcx], 0
    pop rax
    pop rcx
    ret
.end:

; The Win64 CONTEXT structure is 1232 bytes aligned to 16. The shadow
; space below it is also used to preserve RCX before calling the dispatcher.
%macro entry 2
global %1
%1:
    pushfq
.pushed:
    sub rsp, 1264
.framed:
    mov [rsp], rcx
    lea rcx, [rsp + 32]
    save_context 1264
    mov rax, [rsp]
    mov [rcx + 128], rax
%if %2 != 2
    ; The exception happens in RaiseException itself, not in its caller, as
    ; address and context tell. A handler that continues returns from here.
    lea rax, [rcx - 32]
    mov [rcx + 152], rax
    lea rax, [.resume]
    mov [rcx + 248], rax
%endif
    mov edx, %2
    jmp dispatch
.resume:
    add rsp, 1264
    popfq
    ret
.end:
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
.framed:
    mov [r8], rsp
    mov rax, rcx
    mov rcx, rdx
    call rax
wxe_consolidate_return:
    add rsp, 40
    ret
consolidate_end:

; The kernel enters here after a processor exception. Every general register
; still belongs to the interrupted code. RSP is aligned and points to RIP,
; RFLAGS and RSP of that code, followed by the exception code, the parameter
; count and two parameters.
extern wxe_dispatch_fault
; CONTEXT, then a copy of the interrupted state in the layout of a processor
; interrupt frame, which the unwind data below refers to.
FAULT equ 1232 + 48
global KiUserExceptionDispatcher
KiUserExceptionDispatcher:
    sub rsp, FAULT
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
    mov rax, [rsp + FAULT]
    mov [rsp + 248], rax
    mov [rsp + 1232], rax
    mov eax, [rsp + FAULT + 8]
    mov [rsp + 68], eax
    mov [rsp + 1232 + 16], rax
    mov rax, [rsp + FAULT + 16]
    mov [rsp + 152], rax
    mov [rsp + 1232 + 24], rax
    mov eax, cs
    mov [rsp + 1232 + 8], rax
    mov eax, ss
    mov [rsp + 1232 + 32], rax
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
fault_body:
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
    lea rdx, [rbp + FAULT]
    call wxe_dispatch_fault
    test r12d, r12d
    jz .resume
    mov eax, r12d
    xor edx, edx
    xrstor64 [r13]
.resume:
    mov r11, rbp
    jmp restore
fault_end:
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

; Stack walks pass these routines on their way from a handler to the code
; that raised the exception, so they need unwind data like compiled ones.
%macro function 3
    dd %1 wrt ..imagebase, %2 wrt ..imagebase, %3 wrt ..imagebase
%endmacro
%macro raise_info 1
align 4
%1_info:
    db 1, %1.framed - %1, 3, 0
    db %1.framed - %1, 0x01 ; UWOP_ALLOC_LARGE
    dw 1264 / 8
    db %1.pushed - %1, 0x02 ; UWOP_ALLOC_SMALL 8
    dw 0
%endmacro
%macro saved 2 ; register, offset in CONTEXT
    db 0, %1 << 4 | 4 ; UWOP_SAVE_NONVOL
    dw %2 / 8
%endmacro

section .xdata rdata align=8
raise_info RaiseException
raise_info _CxxThrowException
raise_info RtlRaiseException
align 4
chkstk_info: ; touching the end of the stack raises an exception right here
    db 1, __chkstk.pushed - __chkstk, 2, 0
    db 2, 0x00 ; UWOP_PUSH_NONVOL RAX
    db 1, 0x10 ; UWOP_PUSH_NONVOL RCX
align 4
dispatch_info:
    db 1, 0, 3, 0
    db 0, 0x01
    dw 1264 / 8
    db 0, 0x02
    dw 0
align 4
consolidate_info:
    db 1, wxe_consolidate.framed - wxe_consolidate, 1, 0
    db wxe_consolidate.framed - wxe_consolidate, 0x42 ; UWOP_ALLOC_SMALL 40
    dw 0
align 4
fault_info:
    db 1, 0, 14, 5 ; frame register RBP
    db 0, 0x03 ; UWOP_SET_FPREG
    saved 3, 144
    saved 5, 160
    saved 7, 176
    saved 12, 216
    saved 13, 224
    db 0, 0x01
    dw 1232 / 8
    db 0, 0x0a ; UWOP_PUSH_MACHFRAME

; Sorted by address.
section .pdata rdata align=4
    function __chkstk, __chkstk.end, chkstk_info
    function RaiseException, RaiseException.end, RaiseException_info
    function _CxxThrowException, _CxxThrowException.end, _CxxThrowException_info
    function RtlRaiseException, RtlRaiseException.end, RtlRaiseException_info
    function wxe_consolidate, consolidate_end, consolidate_info
    function fault_body, fault_end, fault_info
    function dispatch, restore, dispatch_info
