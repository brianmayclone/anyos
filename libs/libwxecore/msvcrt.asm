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

function strlen
    xor eax,eax
.loop:
    cmp byte [rcx+rax],0
    je .done
    inc rax
    jmp .loop
.done:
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
    dw 'S','F',' ','P','r','o',0
    times 92-($-.font) db 0
    dw 'S','F',' ','P','r','o',0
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
