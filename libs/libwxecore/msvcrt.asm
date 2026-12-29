; Position-independent Win64 leaf routines for the generated PE DLLs.
; Strings and floating-point operations stay entirely in the PE process.
; Each record holds a NUL-terminated export name, u16 length and code.
bits 64
%macro function 1
    %push export
%ifidn __OUTPUT_FORMAT__,bin
    %defstr %%name %1
    db %%name,0
    dw %$end-%$start
    %$start:
%else
    global test_%1
    test_%1:
%endif
    %1:
%endmacro
%macro endfunction 0
    %$end:
    %pop
%endmacro

%define TEB_ERRNO 0x810             ; Same private offset as the PE32 CRT
function _errno
    mov rax,[gs:0x30]              ; NtTib.Self
    add rax,TEB_ERRNO
    ret
endfunction

function crt_search_result
    cmp rax,-1
    jne .done
    mov ecx,[gs:0x68]              ; LastError, unknown errors map to EINVAL
    cmp ecx,18                     ; file, path, end -> ENOENT (2)
    ja .invalid
    lea rdx,[rel .errors]
    movzx ecx,byte [rdx+rcx]
    mov [gs:TEB_ERRNO],ecx
.done: ret
.invalid: mov dword [gs:TEB_ERRNO],22
    ret
.errors: db 22,22,2,2,24,13,22,22,12,22,22,22,22,22,22,22,22,22,2 ; 4,5,8 -> EMFILE,EACCES,ENOMEM
endfunction
; Ordinary C nonlocal returns, using the Win64 256-byte _JUMP_BUFFER.
; Frame is preserved for ABI consumers. There is no SEH unwind pass here.
function _setjmp
    mov [rcx],rdx
    mov [rcx+8],rbx
    lea rax,[rsp+8]
    mov [rcx+16],rax
    mov [rcx+24],rbp
    mov [rcx+32],rsi
    mov [rcx+40],rdi
    mov [rcx+48],r12
    mov [rcx+56],r13
    mov [rcx+64],r14
    mov [rcx+72],r15
    mov rax,[rsp]
    mov [rcx+80],rax
    stmxcsr [rcx+88]
    fnstcw [rcx+92]
    mov word [rcx+94],0
%assign i 6
%rep 10
    movdqu [rcx+i*16],xmm%+i
%assign i i+1
%endrep
    xor eax,eax
    ret
endfunction

function longjmp
    mov eax,edx
    cmp eax,1
    adc eax,0
    mov rbx,[rcx+8]
    mov rbp,[rcx+24]
    mov rsi,[rcx+32]
    mov rdi,[rcx+40]
    mov r12,[rcx+48]
    mov r13,[rcx+56]
    mov r14,[rcx+64]
    mov r15,[rcx+72]
    ldmxcsr [rcx+88]
    fldcw [rcx+92]
%assign i 6
%rep 10
    movdqu xmm%+i,[rcx+i*16]
%assign i i+1
%endrep
    mov rsp,[rcx+16]
    jmp [rcx+80]
endfunction

; HRESULT zero would incorrectly tell applications that a COM interface
; was returned. Clear the output and fail before they dereference it.
function CoCreateInstance
    mov rax, [rsp + 40]
    test rax,rax
    jz .done
    mov qword [rax], 0
.done:
    mov eax, 0x80004001 ; E_NOTIMPL
    ret
endfunction

function CreateStreamOnHGlobal
    test r8,r8
    jz .done
    mov qword [r8], 0
.done:
    mov eax, 0x80004001
    ret
endfunction

; Run one FLS destructor at a time with the normal Win64 shadow area.
; The kernel only supplies the address and argument to the calling thread.
function FlsFree
    push rbx
    sub rsp,48
    mov ebx,ecx
.next:
    mov r10d,ebx
    lea rdx,[rsp+32]
    mov eax,0x0287
    syscall
    cmp eax,2
    jne .done
    mov rcx,[rsp+40]
    call [rsp+32]
    jmp .next
.done:
    add rsp,48
    pop rbx
    ret
endfunction

%macro release_fiber 0
    sub rsp,64
    mov dword [rsp+48],0
%%next:
    mov r10d,[rsp+48]
    lea rdx,[rsp+32]
    mov eax,0x0288
    syscall
    test eax,eax
    jz %%done
    mov [rsp+48],eax
    mov rcx,[rsp+40]
    call [rsp+32]
    jmp %%next
%%done:
    add rsp,64
%endmacro

; r12d holds status. Enter with RSP aligned. ExitThread and _endthreadex
; abandon the worker stack, but must still run TLS destructors before the
; kernel frees the slots. The kernel names each library once, so a nested
; ExitThread cannot detach twice.
%macro finish_worker 0
    release_fiber
    sub rsp,48
%%detach:
    lea r10,[rsp+32]
    mov eax,0x0339                  ; next library: base and function
    syscall
    test eax,eax
    jz %%exit
    mov rcx,[rsp+32]
    mov edx,3                       ; DLL_THREAD_DETACH
    xor r8d,r8d
    call [rsp+40]
    jmp %%detach
%%exit:
    mov edx,r12d
    xor r10d,r10d
    mov eax,2                       ; NtTerminateThread
    syscall
    ud2
%endmacro

; CreateThread and _beginthreadex share a six-argument Win64 ABI.
; The kernel publishes a private stack and TEB before waking the worker.
function CreateThread
    test rcx,rcx
    jnz .unsupported
    lea r10,[rel .worker]
    mov eax,0x027a
    syscall
    ret
.unsupported:
    mov dword [gs:0x68],50
    xor eax,eax
    ret
.worker:
    pop r12                         ; LPTHREAD_START_ROUTINE
    pop r13                         ; user parameter
    pop rsi                         ; {module, callback} array
    pop rdi                         ; count
    sub rsp,32                      ; shadow space, aligned at call
    xor ebx,ebx
.attach:
    cmp rbx,rdi
    jae .start
    mov rcx,[rsi]
    mov edx,2                       ; DLL_THREAD_ATTACH
    xor r8d,r8d
    call [rsi+8]
    add rsi,16
    inc rbx
    jmp .attach
.start:
    mov rcx,r13
    call r12
    mov r12d,eax
    finish_worker
endfunction

; Execute in kernelbase, outside the module being released.
function FreeLibraryAndExitThread
    push rdx                        ; aligns RSP
    mov r12d,edx
    mov r10,rcx
    mov eax,0x02fe
    syscall
    finish_worker
endfunction

function ExitThread
    push rcx
    mov r12d,ecx
    finish_worker
endfunction

; The UCRT API sets use one process-local data area. Offsets agree
; with WXE_CRT_DATA and WXE_IOB_ADDR in wxedll.rs.
function _set_app_type
    mov rax,0x7ffee000762c
    mov [rax],ecx
    ret
endfunction

function _query_app_type
    mov rax,0x7ffee000762c
    mov eax,[rax]
    ret
endfunction

function _set_fmode
    cmp ecx,0x4000                  ; _O_TEXT
    je .store
    cmp ecx,0x8000                  ; _O_BINARY
    je .store
    cmp ecx,0x10000                 ; _O_WTEXT
    je .store
    mov eax,22                      ; EINVAL
    ret
.store:
    mov rax,0x7ffee0007610
    mov [rax],ecx
    xor eax,eax
    ret
endfunction

function __acrt_iob_func
    xor eax,eax
    cmp ecx,2
    ja .done
    imul ecx,ecx,48
    mov rax,0x7ffee0007080
    add rax,rcx
.done:
    ret
endfunction

; Both CRT interfaces share the three process-local 48-byte FILEs.
; MSVCRT's Win64 layout starts with _ptr, _cnt, padding, _base.
; The streams are unbuffered. Return live fields so a caller can cache
; their addresses and observe later changes to the buffer and count.
function _get_stream_buffer_pointers
    test rcx,rcx
    jz .invalid
    test rdx,rdx
    jz .pointer
    lea rax,[rcx+16]
    mov [rdx],rax
.pointer:
    test r8,r8
    jz .count
    mov [r8],rcx
.count:
    test r9,r9
    jz .ok
    lea rax,[rcx+8]
    mov [r9],rax
.ok:
    xor eax,eax
    ret
.invalid:
    mov dword [gs:TEB_ERRNO],22
    mov eax,22
    ret
endfunction

; Only aligned blocks are read. They never cross into another page.
function strlen
    mov r8,rcx
    and r8,-16
    and ecx,15                      ; bytes of the first block in front of the string
    pxor xmm0,xmm0
    pcmpeqb xmm0,[r8]
    pmovmskb eax,xmm0
    shr eax,cl
    test eax,eax
    jz .far
    bsf eax,eax
    ret
.far:
    neg rcx                         ; length at the start of the block
.block:
    pxor xmm0,xmm0
    add r8,16
    add rcx,16
    pcmpeqb xmm0,[r8]
    pmovmskb eax,xmm0
    test eax,eax
    jz .block
    bsf eax,eax
    add rax,rcx
    ret
endfunction

function strncmp
    xor eax,eax
    test r8,r8
    jz .done
.loop:
    movzx eax,byte [rcx]
    movzx r9d,byte [rdx]
    sub eax,r9d
    jnz .done
    test r9d,r9d
    jz .done
    inc rcx
    inc rdx
    dec r8
    jnz .loop
.done:
    ret
endfunction

function wcslen
    test cl,1                       ; blocks would split its characters
    jnz .odd
    mov r8,rcx
    and r8,-16
    and ecx,15
    pxor xmm0,xmm0
    pcmpeqw xmm0,[r8]
    pmovmskb eax,xmm0
    shr eax,cl
    test eax,eax
    jz .far
    bsf eax,eax
    shr eax,1
    ret
.far:
    neg rcx
.block:
    pxor xmm0,xmm0
    add r8,16
    add rcx,16
    pcmpeqw xmm0,[r8]
    pmovmskb eax,xmm0
    test eax,eax
    jz .block
    bsf eax,eax
    add rax,rcx
    shr rax,1
    ret
.odd:
    xor eax,eax
.loop:
    cmp word [rcx+rax*2],0
    je .done
    inc rax
    jmp .loop
.done:
    ret
endfunction

function wcscmp
.loop:
    movzx eax,word [rcx]
    movzx r8d,word [rdx]
    sub eax,r8d
    jnz .done
    test r8d,r8d
    jz .done
    add rcx,2
    add rdx,2
    jmp .loop
.done:
    ret
endfunction

function wcschr
.loop:
    cmp word [rcx],dx
    je .found
    cmp word [rcx],0
    je .absent
    add rcx,2
    jmp .loop
.found:
    mov rax,rcx
    ret
.absent:
    xor eax,eax
    ret
endfunction

function wcscpy
    mov rax,rcx
.loop:
    mov r8w,[rdx]
    mov [rcx],r8w
    test r8w,r8w
    jz .done
    add rdx,2
    add rcx,2
    jmp .loop
.done:
    ret
endfunction

function wcsncpy
    mov rax,rcx
    test r8,r8
    jz .done
.loop:
    mov r9w,[rdx]
    mov [rcx],r9w
    add rcx,2
    test r9w,r9w
    jz .pad
    add rdx,2
.pad:
    dec r8
    jnz .loop
.done:
    ret
endfunction

; Parse a C-locale decimal prefix, including sign, point and exponent.
; Keep a signed decimal scale while collecting the significant digits.
function _wtof
    xor r8d,r8d
    xor r9d,r9d
    xor r10d,r10d
    xorpd xmm0,xmm0
    mov eax,10
    cvtsi2sd xmm1,eax
.skip:
    movzx eax,word [rcx]
    cmp eax,32
    je .space
    sub eax,9
    cmp eax,4
    ja .sign
.space:
    add rcx,2
    jmp .skip
.sign:
    cmp word [rcx],'-'
    sete r8b
    je .past_sign
    cmp word [rcx],'+'
    jne .digits
.past_sign:
    add rcx,2
.digits:
    movzx eax,word [rcx]
    cmp eax,'.'
    jne .digit
    test r9d,r9d
    jnz .scale
    inc r9d
    jmp .next
.digit:
    sub eax,'0'
    cmp eax,9
    ja .exponent
    mulsd xmm0,xmm1
    cvtsi2sd xmm2,eax
    addsd xmm0,xmm2
    sub r10d,r9d
.next:
    add rcx,2
    jmp .digits
.exponent:
    movzx eax,word [rcx]
    or eax,32
    cmp eax,'e'
    jne .scale
    add rcx,2
    xor r9d,r9d
    xor edx,edx
    cmp word [rcx],'-'
    sete r9b
    je .next_exp
    cmp word [rcx],'+'
    jne .exp_digit
.next_exp:
    add rcx,2
.exp_digit:
    movzx eax,word [rcx]
    sub eax,'0'
    cmp eax,9
    ja .apply_exp
    imul edx,10
    add edx,eax
    cmp edx,1000
    jb .next_exp
.apply_exp:
    test r9d,r9d
    jz .positive
    neg edx
.positive:
    add r10d,edx
.scale:
    test r10d,r10d
    jz .result
    js .divide
    mulsd xmm0,xmm1
    dec r10d
    jmp .scale
.divide:
    divsd xmm0,xmm1
    inc r10d
    jmp .scale
.result:
    test r8d,r8d
    jz .done
    mov rax,0x8000000000000000
    movq xmm1,rax
    xorpd xmm0,xmm1
.done:
    ret
endfunction

; The user's original home area survives the process heap syscall.
function _wcsdup
    test rcx,rcx
    jz .null
    mov [rsp+8],rcx
    xor r10d,r10d
.count:
    add r10,2
    cmp word [rcx+r10-2],0
    jne .count
    mov eax,0x200
    syscall
    test rax,rax
    jz .null
    mov rcx,[rsp+8]
    xor edx,edx
.copy:
    mov r8w,[rcx+rdx]
    mov [rax+rdx],r8w
    add rdx,2
    test r8w,r8w
    jnz .copy
    ret
.null:
    xor eax,eax
    ret
endfunction

function wcscat
    mov rax,rcx
.find:
    cmp word [rcx],0
    je .copy
    add rcx,2
    jmp .find
.copy:
    mov r8w,[rdx]
    mov [rcx],r8w
    add rdx,2
    add rcx,2
    test r8w,r8w
    jnz .copy
    ret
endfunction

; Win64 variadic arguments start at the third home slot. Call the shared
; wide formatter with a 1024-character buffer limit and that va_list.
function wsprintfW
    mov [rsp+24],r8
    mov [rsp+32],r9
    lea rax,[rsp+24]
    sub rsp,56
    mov [rsp+48],rax
    mov r9,rdx
    mov rdx,rcx
    mov r8d,1024
    xor r10d,r10d
    mov eax,0x230
    syscall
    add rsp,56
    ret
endfunction

; SHLWAPI bounded formatter. Arguments after the format start at slot 4.
function wnsprintfW
    test edx,edx
    jle .invalid
    mov [rsp+32],r9
    lea rax,[rsp+32]
    sub rsp,56
    mov [rsp+48],rax
    mov r9,r8
    mov r8d,edx
    mov rdx,rcx
    xor r10d,r10d
    mov eax,0x230
    syscall
    add rsp,56
    ret
.invalid:
    mov eax,-1
    ret
endfunction

; Enumerate the primary TrueType family bundled with anyOS. Only the
; default charset and an empty family filter are supported for now.
; Tail-call into the PE callback, preserving the caller's LPARAM in r9.
function EnumFontFamiliesExW
    test rcx,rcx
    jz .none
    test rdx,rdx
    jz .none
    test r8,r8
    jz .none
    cmp word [rdx+28],0
    jne .none
    cmp byte [rdx+23],1
    jne .none
    mov rax,r8
    lea rcx,[rel .font]
    lea rdx,[rel .metrics]
    mov r8d,4
    jmp rax
.none:
    xor eax,eax
    ret
.font:
    dd -14,0,0,0,400
    db 0,0,0,1,0,0,0,0
    dw 'I','n','t','e','r',0
    times 92-($-.font) db 0
    dw 'I','n','t','e','r',0
    times 348-($-.font) db 0
.metrics:
    dd 14,11,3,0,0,7,14,400,0,96,96
    dw 32,0xffff,'?',32
    db 0,0,0,5,1
    times 100-($-.metrics) db 0
endfunction

function PathFindFileNameW
    mov rax,rcx
    test rcx,rcx
    jz .done
.loop:
    movzx edx,word [rcx]
    test edx,edx
    jz .done
    add rcx,2
    cmp edx,47
    je .sep
    cmp edx,92
    je .sep
    cmp edx,58
    jne .loop
.sep:
    mov rax,rcx
    jmp .loop
.done:
    ret
endfunction

function GetFileTitleW
    test rcx,rcx
    jz .invalid
    mov r9,rcx
.scan:
    movzx eax,word [rcx]
    test eax,eax
    jz .length
    add rcx,2
    cmp eax,47
    je .sep
    cmp eax,92
    je .sep
    cmp eax,58
    jne .scan
.sep:
    mov r9,rcx
    jmp .scan
.length:
    sub rcx,r9
    jz .invalid
    shr rcx,1
    inc ecx
    movzx r8d,r8w
    mov eax,ecx
    cmp ecx,r8d
    ja .done
    test rdx,rdx
    jz .invalid
.copy:
    movzx eax,word [r9]
    mov [rdx],ax
    add rdx,2
    add r9,2
    dec ecx
    jnz .copy
    xor eax,eax
.done:
    ret
.invalid:
    mov eax,-1
    ret
endfunction

; Lookup in the loaded PE table and send WM_COMMAND synchronously. The
; Windows procedure and its stack stay in user mode throughout the call.
function TranslateAcceleratorW
    mov [rsp+8],rcx
    mov r10,rcx
    mov eax,0x132                 ; TRANSLATE_ACCEL
    syscall
    test eax,eax
    jz .done
    mov [rsp+16],eax
    mov r10,[rsp+8]
    mov eax,0x12d                 ; GET_WINDOW
    syscall
    test rax,rax
    jz .done
    mov rcx,[rsp+8]
    mov edx,0x111
    mov r8d,[rsp+16]
    xor r9d,r9d
    sub rsp,40
    call rax
    add rsp,40
    mov eax,1
.done:
    ret
endfunction

; SendMessage on a built-in RichEdit control. EDITSTREAM has four-byte
; packing, hence the Win64 callback pointer at 12. Keep all user pointers
; and callback invocation in the PE process. The kernel handles conversion.
function edit_stream
    test r9,r9
    jz .empty
    mov dword [r9+8],87          ; ERROR_INVALID_PARAMETER
    cmp qword [r9+12],0
    jz .empty
    cmp r8,1                     ; SF_TEXT
    je .start
    cmp r8,17                    ; SF_TEXT | SF_UNICODE
    jne .empty
.start:
    sub rsp,104                  ; 32 bytes home, then locals
    mov [rsp+32],rcx             ; HWND
    mov [rsp+40],rdx             ; message
    mov [rsp+48],r8              ; format
    mov [rsp+56],r9              ; EDITSTREAM
    mov dword [rsp+72],0         ; transferred
    mov dword [rsp+84],0         ; returned char count
    mov dword [r9+8],8           ; ERROR_NOT_ENOUGH_MEMORY
    mov r10d,131073              ; one byte past max UTF-16 for EOF
    mov eax,0x200                ; WXE_PRIV_HEAP_ALLOC
    syscall
    mov [rsp+64],rax
    test rax,rax
    jz .return
    mov r9,[rsp+56]
    mov dword [r9+8],13          ; ERROR_INVALID_DATA
    cmp dword [rsp+40],0x449
    je .in
    mov r10,[rsp+32]
    mov rdx,[rsp+48]
    mov r8,rax
    mov r9d,131072
    mov eax,0x134                ; STREAM_OUT
    syscall
    cmp rax,-1
    je .free
    mov [rsp+88],eax             ; total outgoing bytes
    shr rax,32
    mov [rsp+84],eax
.out:
    mov r8d,[rsp+88]
    sub r8d,[rsp+72]
    jz .success
    jmp .chunk
.in:
    mov r8d,131073
    sub r8d,[rsp+72]
    jz .free
.chunk:
    cmp r8d,4096
    jbe .invoke
    mov r8d,4096
.invoke:
    mov [rsp+80],r8d             ; requested byte count
    mov dword [rsp+76],0
    lea r9,[rsp+76]              ; pcb
    mov edx,[rsp+72]
    add rdx,[rsp+64]
    mov rax,[rsp+56]
    mov rcx,[rax]                ; dwCookie
    call qword [rax+12]
    test eax,eax
    jnz .error
    mov eax,[rsp+76]
    cmp eax,[rsp+80]
    ja .invalid
    add [rsp+72],eax
    cmp dword [rsp+40],0x449
    je .read
    test eax,eax
    jnz .out
    jmp .invalid
.read:
    test eax,eax
    jnz .in
    mov r10,[rsp+32]
    mov rdx,[rsp+48]
    mov r8,[rsp+64]
    mov r9d,[rsp+72]
    mov eax,0x133                ; STREAM_IN
    syscall
    cmp rax,-1
    je .invalid
    mov [rsp+84],eax
.success:
    mov r9,[rsp+56]
    mov dword [r9+8],0
    jmp .free
.invalid:
    mov eax,13
.error:
    mov r9,[rsp+56]
    mov [r9+8],eax
    mov dword [rsp+84],0
.free:
    mov r10,[rsp+64]
    mov eax,0x201                ; WXE_PRIV_HEAP_FREE
    syscall
.return:
    ; A PE can ignore EDITSTREAM.dwError. Notify the native editor on
    ; failed input only, including errors inside the PE's own callback.
    cmp dword [rsp+40],0x449
    jne .result
    mov r9,[rsp+56]
    cmp dword [r9+8],0
    je .result
    mov r10,[rsp+32]
    mov eax,0x135               ; EDIT_LOAD_FAILED
    syscall
.result:
    mov eax,[rsp+84]
    add rsp,104
    ret
.empty:
    cmp edx,0x449
    jne .done
    mov r10,rcx
    mov eax,0x135               ; unsupported EM_STREAMIN format
    syscall
.done:
    xor eax,eax
    ret
endfunction

function abort
    xor r10d,r10d
    mov edx,3
    mov eax,1
    syscall
    ud2
endfunction

; Round upward independently of the caller's rounding mode.
function ceilf
    movss [rsp+8],xmm0
    fnstcw [rsp+12]
    movzx eax,word [rsp+12]
    and ax,0xf3ff
    or ax,0x0800
    mov [rsp+14],ax
    fld dword [rsp+8]
    fldcw [rsp+14]
    frndint
    fldcw [rsp+12]
    fstp dword [rsp+8]
    movss xmm0,[rsp+8]
    ret
endfunction

; Stay on the calling thread's mappings for ordinary CRT copies. Each
; generated export is relocated independently, so share code at assembly
; time only. RDI and RSI are nonvolatile under the Win64 ABI.
%macro copy_forward 0
    push rdi
    push rsi
    mov rdi,rcx
    mov rsi,rdx
    mov rcx,r8
    rep movsb
    pop rsi
    pop rdi
    ret
%endmacro

function memcpy
    mov rax,rcx
    copy_forward
endfunction

function memmove
    mov rax,rcx
    sub rcx,rdx
    jz .done
    cmp rcx,r8
    jb .reverse
    mov rcx,rax
    copy_forward
.reverse:
    ; Only a destination inside and above the source needs a reverse
    ; copy. Keep DF clear even if the caller faults on an unmapped page.
    cmp r8,8
    jb .tail
    sub r8,8
    mov r9,[rdx+r8]
    mov [rax+r8],r9
    jmp .reverse
.tail:
    test r8,r8
    jz .done
    dec r8
    mov r9b,[rdx+r8]
    mov [rax+r8],r9b
    jmp .tail
.done:
    ret
endfunction

function memset
    push rdi
    mov rdi,rcx
    mov r9,rcx
    mov rcx,r8
    mov eax,edx
    rep stosb
    mov rax,r9
    pop rdi
    ret
endfunction

; Never access past either end, including when a string ends at a page boundary.
function memcmp
    xor eax,eax
.block:
    cmp r8,16
    jb .tail
    movdqu xmm0,[rcx]
    movdqu xmm1,[rdx]
    pcmpeqb xmm0,xmm1
    pmovmskb r9d,xmm0
    xor r9d,0xffff
    jnz .diff
    add rcx,16
    add rdx,16
    sub r8,16
    jmp .block
.diff:
    bsf r9d,r9d
    add rcx,r9
    add rdx,r9
.tail:
    test r8,r8
    jz .done
    movzx eax,byte [rcx]
    movzx r9d,byte [rdx]
    sub eax,r9d
    jnz .done
    inc rcx
    inc rdx
    dec r8
    jmp .tail
.done:
    ret
endfunction

function memchr
    mov rax,rcx
    cmp r8,16
    jb .tail
    movzx r9d,dl
    imul r9d,r9d,0x01010101
    movd xmm1,r9d
    pshufd xmm1,xmm1,0
.block:
    movdqu xmm0,[rax]
    pcmpeqb xmm0,xmm1
    pmovmskb r9d,xmm0
    test r9d,r9d
    jnz .found
    add rax,16
    sub r8,16
    cmp r8,16
    jae .block
.tail:
    test r8,r8
    jz .missing
.loop:
    cmp byte [rax],dl
    je .done
    inc rax
    dec r8
    jnz .loop
.missing:
    xor eax,eax
    ret
.found:
    bsf r9d,r9d
    add rax,r9
.done:
    ret
endfunction

function strchr
    mov rax,rcx
.loop:
    cmp byte [rax],dl
    je .done
    cmp byte [rax],0
    je .missing
    inc rax
    jmp .loop
.missing:
    xor eax,eax
.done:
    ret
endfunction

function strrchr
    xor eax,eax
.loop:
    cmp byte [rcx],dl
    cmove rax,rcx
    cmp byte [rcx],0
    je .done
    inc rcx
    jmp .loop
.done:
    ret
endfunction

function strcmp
.loop:
    movzx eax,byte [rcx]
    movzx r8d,byte [rdx]
    sub eax,r8d
    jnz .done
    test r8d,r8d
    jz .done
    inc rcx
    inc rdx
    jmp .loop
.done:
    ret
endfunction

function strcpy
    mov rax,rcx
.loop:
    mov r8b,[rdx]
    mov [rcx],r8b
    inc rdx
    inc rcx
    test r8b,r8b
    jnz .loop
    ret
endfunction

function strncpy
    mov rax,rcx
    test r8,r8
    jz .done
.loop:
    mov r9b,[rdx]
    mov [rcx],r9b
    inc rcx
    test r9b,r9b
    jz .pad
    inc rdx
.pad:
    dec r8
    jnz .loop
.done:
    ret
endfunction

function strncat
    mov rax,rcx
    test r8,r8
    jz .done
.find:
    cmp byte [rcx],0
    je .copy
    inc rcx
    jmp .find
.copy:
    mov r9b,[rdx]
    mov [rcx],r9b
    test r9b,r9b
    jz .done
    inc rcx
    inc rdx
    dec r8
    jnz .copy
    mov byte [rcx],0
.done:
    ret
endfunction

function strcat
    mov rax,rcx
.find:
    cmp byte [rcx],0
    je .copy
    inc rcx
    jmp .find
.copy:
    mov r8b,[rdx]
    mov [rcx],r8b
    inc rdx
    inc rcx
    test r8b,r8b
    jnz .copy
    ret
endfunction

function _strdup
    test rcx,rcx
    jz .null
    mov [rsp+8],rcx
    xor r10d,r10d
.count:
    inc r10
    cmp byte [rcx+r10-1],0
    jne .count
    mov eax,0x200
    syscall
    test rax,rax
    jz .null
    mov rcx,[rsp+8]
    xor edx,edx
.copy:
    mov r8b,[rcx+rdx]
    mov [rax+rdx],r8b
    inc rdx
    test r8b,r8b
    jnz .copy
    ret
.null:
    xor eax,eax
    ret
endfunction

function fputs
    mov r9,rdx
    mov r10,rcx
    mov edx,1
    xor r8d,r8d
.count:
    cmp byte [rcx+r8],0
    je .write
    inc r8
    jmp .count
.write:
    mov [rsp+8],r8
    mov eax,0x231 ; fwrite(ptr, 1, count, stream)
    syscall
    cmp rax,[rsp+8]
    sbb eax,eax
    ret
endfunction

; Match the selected Windows build in the PEB.
function RtlGetVersion
    test rcx,rcx
    jz .bad
    cmp dword [rcx],276
    je .basic
    cmp dword [rcx],284
    jne .bad
    mov dword [rcx+276],0
    mov dword [rcx+280],0x10000 ; VER_NT_WORKSTATION
.basic:
    mov dword [rcx+4],10
    mov dword [rcx+8],0
%ifidn __OUTPUT_FORMAT__,bin
    mov rax,[gs:0x60]
    movzx eax,word [rax+0x120]
    mov [rcx+12],eax
%else
    ; The standalone host test has no Windows TEB.
    mov dword [rcx+12],19041
%endif
    mov dword [rcx+16],2
    ; Clear all 128 WCHARs, ending exactly at the basic layout's limit.
    xor eax,eax
    mov edx,256
.clear_csd:
    mov [rcx+rdx+12],rax
    sub edx,8
    jnz .clear_csd
    ret
.bad:
    mov eax,0xc000000d
    ret
endfunction

function strstr
    mov rax,rcx
.try:
    xor r8d,r8d
.match:
    mov r9b,[rdx+r8]
    test r9b,r9b
    jz .done
    cmp byte [rax+r8],0
    je .missing
    cmp [rax+r8],r9b
    jne .next
    inc r8
    jmp .match
.next:
    inc rax
    jmp .try
.missing:
    xor eax,eax
.done:
    ret
endfunction

; Byte functions in the C locale leave EOF and non-ASCII bytes alone.
function tolower
    lea eax,[rcx+32]
    sub ecx,'A'
    cmp ecx,26
    jb .done
    lea eax,[rcx+'A']
.done:
    ret
endfunction

function toupper
    lea eax,[rcx-32]
    sub ecx,'a'
    cmp ecx,26
    jb .done
    lea eax,[rcx+'a']
.done:
    ret
endfunction

; The default MSVCRT C locale folds ASCII only.
function _stricmp
.loop:
    movzx eax,byte [rcx]
    movzx r8d,byte [rdx]
    lea r9d,[rax-'A']
    cmp r9d,'Z'-'A'
    ja .second
    add eax,32
.second:
    lea r9d,[r8-'A']
    cmp r9d,'Z'-'A'
    ja .compare
    add r8d,32
.compare:
    sub eax,r8d
    jnz .done
    test r8d,r8d
    jz .done
    inc rcx
    inc rdx
    jmp .loop
.done:
    ret
endfunction

; SRW locks use a single aligned word. -1 denotes a writer and a
; nonnegative value is the reader count. On contention sleep in anyOS.
; Sleep while the dword at rcx+%1 is edx, until a wake_word there.
%macro wait_word 1
    push rcx
    lea r10,[rcx+%1]
    mov r8d,-1
    mov eax,0x0331
    syscall
    pop rcx
%endmacro
; Wake the first %2 threads that sleep at rcx+%1. Only the address is used:
; another thread may have freed the lock by now.
%macro wake_word 2
    push rcx
    lea r10,[rcx+%1]
    mov edx,%2
    mov eax,0x0332
    syscall
    pop rcx
%endmacro

; The low dword of an SRW lock: bits 0 to 30 count the readers, all of them
; set mean exclusive access. Bit 31 says that threads sleep.
%macro srw_acquire 2
    mov r9d,128
%%retry:
    mov eax,[rcx]
%%check:
%if %1
    mov edx,eax
    and edx,0x7fffffff
    cmp edx,0x7ffffffe
    jae %%busy
    lea edx,[rax+1]
%else
    test eax,0x7fffffff
    jnz %%busy
    mov edx,eax
    or edx,0x7fffffff
%endif
    lock cmpxchg [rcx],edx
    jne %%check
    jmp %%done
%%busy:
%if %2
    xor eax,eax
    ret
%else
    dec r9d
    js %%sleep
    pause
    jmp %%retry
%%sleep:
    mov edx,eax
    or edx,0x80000000
    cmp edx,eax
    je %%wait
    lock cmpxchg [rcx],edx
    jne %%check
%%wait:
    wait_word 0
    mov r9d,128
    jmp %%retry
%endif
%%done:
    mov eax,1
%endmacro
%macro srw_release 1
%if %1
    mov eax,-1
    lock xadd [rcx],eax
    cmp eax,0x80000001
    jne %%done
    mov eax,0x80000000
    xor edx,edx
    lock cmpxchg [rcx],edx
    jne %%done
%else
    xor eax,eax
    xchg [rcx],eax
    test eax,eax
    jns %%done
%endif
    wake_word 0,-1
%%done:
%endmacro

function InitializeSRWLock
    mov qword [rcx],0
    ret
endfunction
function AcquireSRWLockExclusive
    srw_acquire 0,0
    ret
endfunction
function AcquireSRWLockShared
    srw_acquire 1,0
    ret
endfunction
function TryAcquireSRWLockExclusive
    srw_acquire 0,1
    ret
endfunction
function TryAcquireSRWLockShared
    srw_acquire 1,1
    ret
endfunction
function ReleaseSRWLockExclusive
    srw_release 0
    ret
endfunction
function ReleaseSRWLockShared
    srw_release 1
    ret
endfunction

; Win64 RTL_CRITICAL_SECTION. The owner is the Win32 thread ID in the
; TEB. The owner word is published atomically before recursion can start.
function InitializeCriticalSection
    xor edx,edx
    mov qword [rcx],0
    mov dword [rcx+8],-1
    mov dword [rcx+12],0
    mov [rcx+16],rdx
    mov [rcx+24],rdx
    mov [rcx+32],rdx
    ret
endfunction
function InitializeCriticalSectionAndSpinCount
    mov qword [rcx],0
    mov dword [rcx+8],-1
    mov dword [rcx+12],0
    mov qword [rcx+16],0
    mov qword [rcx+24],0
    mov edx,edx
    mov [rcx+32],rdx
    mov eax,1
    ret
endfunction

function SetCriticalSectionSpinCount
    mov eax,edx
    xchg [rcx+32],rax
    ret
endfunction

; LockSemaphore at offset 24 is the lock itself: 0 is free, 1 taken and 2 taken
; while others may sleep. Only its owner writes the other fields.
%macro enter_cs 1
    mov rdx,[gs:0x48]
    cmp [rcx+16],rdx
    je %%owned
%if %1 == 0
    ; Poll without locked traffic for a moment. Cap the hint of the program,
    ; so that it cannot starve the owning thread.
    mov r8d,[rcx+32]
    cmp r8d,128
    jae %%enough
    mov r8d,128
%%enough:
    cmp r8d,4096
    jbe %%again
    mov r8d,4096
%endif
%%again:
    xor eax,eax
    mov r9d,1
    lock cmpxchg [rcx+24],r9d
    je %%taken
%if %1
    xor eax,eax
    ret
%else
%%poll:
    dec r8d
    js %%sleep
    pause
    cmp dword [rcx+24],0
    je %%again
    jmp %%poll
%%sleep:
    mov eax,2
    xchg [rcx+24],eax
    test eax,eax
    jz %%taken
    mov edx,2
    wait_word 24
    jmp %%sleep
%endif
%%taken:
    mov rdx,[gs:0x48]
    mov [rcx+16],rdx
%%owned:
    inc dword [rcx+8]
    inc dword [rcx+12]
    mov eax,1
%endmacro

%macro leave_cs 0
    dec dword [rcx+8]
    dec dword [rcx+12]
    jnz %%done
    mov qword [rcx+16],0
    xor eax,eax
    xchg [rcx+24],eax
    cmp eax,2
    jne %%done
    wake_word 24,1
%%done:
%endmacro

function EnterCriticalSection
    enter_cs 0
    ret
endfunction
function TryEnterCriticalSection
    enter_cs 1
    ret
endfunction
function LeaveCriticalSection
    leave_cs
    ret
endfunction

; Enqueue while still holding the lock, then drop it, wait and reacquire.
; The waiter belongs to the calling thread, even when another wakes it
; before the second syscall.
%macro sleep_cv 1
    push rbx
    push rsi
    push rdi
    push r12
    mov rsi,rcx
    mov rdi,rdx
    mov ebx,r8d
    mov r12d,r9d
    mov r10,rcx
    mov eax,0x0280
    syscall
    test eax,eax
    jz %%return
%if %1
    mov rcx,rdi
    leave_cs
%else
    mov rcx,rdi
    test r12b,1
    jnz %%read
    srw_release 0
    jmp %%wait
%%read:
    srw_release 1
%endif
%%wait:
    mov r10,rsi
    mov edx,ebx
    mov eax,0x0281
    syscall
    mov ebx,eax
    mov rcx,rdi
%if %1
    enter_cs 0
%else
    test r12b,1
    jnz %%shared
    srw_acquire 0,0
    jmp %%result
%%shared:
    srw_acquire 1,0
%endif
%%result:
    mov eax,ebx
%%return:
    pop r12
    pop rdi
    pop rsi
    pop rbx
    ret
%endmacro
function SleepConditionVariableSRW
    sleep_cv 0
endfunction
function SleepConditionVariableCS
    sleep_cv 1
endfunction

; Win64 passes D2D1_POINT_2F packed in RDX. Use the x87 trigonometric
; instructions to rotate around the supplied center, in degrees.
function D2D1MakeRotateMatrix
    movss [rsp+8],xmm0
    mov dword [rsp+12],180
    fld dword [rsp+8]
    fldpi
    fmulp
    fidiv dword [rsp+12]
    fsincos
    fstp dword [r8]
    fstp dword [r8+4]
    movss xmm0,[r8]
    movss [r8+12],xmm0
    mov eax,[r8+4]
    xor eax,0x80000000
    mov [r8+8],eax
    movq xmm0,rdx
    movaps xmm1,xmm0
    shufps xmm1,xmm1,0
    movaps xmm2,xmm0
    shufps xmm2,xmm2,0x55
    movq xmm3,[r8]
    movq xmm4,[r8+8]
    mulps xmm1,xmm3
    mulps xmm2,xmm4
    subps xmm0,xmm1
    subps xmm0,xmm2
    movq [r8+16],xmm0
    ret
endfunction

function GdiplusStartup
    test rcx,rcx
    jz .done
    mov qword [rcx],0
.done:
    mov eax,6                       ; NotImplemented
    ret
endfunction



function GetCPInfo
    test rdx,rdx
    jz .bad
    mov eax,1
    test ecx,ecx
    jz .write
    cmp ecx,3
    je .write
    cmp ecx,1252
    je .write
    cmp ecx,65001
    jne .bad
    mov eax,4
.write:
    mov [rdx],eax
    mov dword [rdx+4],63            ; '?' and zero padding
    mov qword [rdx+8],0
    mov dword [rdx+16],0
    mov eax,1
    ret
.bad:
    xor eax,eax
    ret
endfunction

; Dynamic TLS is unrelated to the PE loader's static TLS array at gs:58.
; The kernel remains authoritative. Cache successful Win64 reads for low
; indices in private TEB storage (900..cff). PEB c00..dff holds a generation
; per slot so freeing a slot invalidates all threads, including when a later
; allocation reuses its index. Unused TEB entries are initially zero.
function TlsGetValue
    mov r10d,ecx
    cmp ecx,64
    jae .slow
    mov rax,[gs:0x60]
    mov rdx,[rax+r10*8+0xc00]
    inc rdx
    cmp rdx,[gs:r10*8+0x900]
    jne .miss
    mov rax,[gs:r10*8+0xb00]
    mov dword [gs:0x68],0
    ret
.miss:
    mov [rsp+8],r10
    mov [rsp+16],rdx
    mov eax,0x277
    syscall
    cmp dword [gs:0x68],0
    jne .done
    mov r10,[rsp+8]
    mov rdx,[rsp+16]
    mov [gs:r10*8+0xb00],rax
    mov [gs:r10*8+0x900],rdx
.done:
    ret
.slow:
    mov eax,0x277
    syscall
    ret
endfunction

function TlsSetValue
    mov r10d,ecx
    cmp ecx,64
    jae .slow
    mov qword [gs:r10*8+0x900],0
.slow:
    mov eax,0x278
    syscall
    ret
endfunction

function TlsFree
    mov r10d,ecx
    mov [rsp+8],r10
    mov eax,0x276
    syscall
    test eax,eax
    jz .done
    mov r10,[rsp+8]
    cmp r10d,64
    jae .done
    mov rdx,[gs:0x60]
    lock inc qword [rdx+r10*8+0xc00]
.done:
    ret
endfunction
