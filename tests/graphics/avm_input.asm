; Optional read-only test guest for tests/graphics/avm.py --input.
; Assemble with nasm -f bin tests/graphics/avm_input.asm -o key.img
; and place /key.img in the anyOS test image. This uses only VGA text,
; the virtual i8042, and COM1. It never writes to the virtual disk.
bits 16
org 0x7c00
cli
xor ax, ax
mov ds, ax
mov ss, ax
mov sp, 0x7c00
mov ax, 0xb800
mov es, ax
cld

; Enable the keyboard and PS/2 mouse, then consume the mouse ACK.
mov al, 0xae
out 0x64, al
mov al, 0xa8
out 0x64, al
mov al, 0xd4
out 0x64, al
mov al, 0xf4
out 0x60, al
call read
mov di, 480
mov si, ready
call show

poll_input:
    in al, 0x64
    test al, 1
    jz poll_input
    test al, 0x20
    jnz mouse
    in al, 0x60
    ; Observe the full make and break sequence sent by AVM's keyboard menu.
    mov bx, [cad_pos]
    cmp al, [cad_keys + bx]
    jne .reset
    inc bx
    mov [cad_pos], bx
    cmp bx, 8
    jb poll_input
    mov si, cadlabel
    mov di, 1280
    call show
.reset:
    mov word [cad_pos], 0
    cmp al, 0x0f             ; Tab make code
    je .tab
    cmp al, 0x39             ; Space must not activate AVM's Stop button
    je .space
    cmp al, 0x1e             ; A make code
    jne poll_input
    mov si, keylabel
    mov di, 640
    call show
    jmp poll_input
.tab:
    mov si, tablabel
    mov di, 960
    call show
    jmp poll_input
.space:
    mov si, spacelabel
    mov di, 1120
    call show
    jmp poll_input

mouse:
    call read
    mov bl, al
    call read
    mov bh, al
    call read
    mov cl, al
    mov di, 800
    mov si, mouselabel
    call show
    mov al, bl
    call print_hex
    mov al, bh
    call print_hex
    mov al, cl
    call print_hex
    mov al, 10
    out dx, al
    jmp poll_input

show:
    mov dx, 0x3f8
    mov ah, 0x0f
.next:
    lodsb
    test al, al
    jz .done
    out dx, al
    stosw
    jmp .next
.done:
    ret

read:
    in al, 0x64
    test al, 1
    jz read
    in al, 0x60
    ret

print_hex:
    push ax
    shr al, 4
    call digit
    pop ax
    and al, 15
    call digit
    mov al, 32
    out dx, al
    stosw
    ret

digit:
    cmp al, 10
    jb .number
    add al, 7
.number:
    add al, 48
    out dx, al
    stosw
    ret

cad_pos: dw 0
cad_keys: db 0x1d,0x38,0xe0,0x53,0xe0,0xd3,0xb8,0x9d
cadlabel: db 'AVM CAD pass',10,0
ready: db 'AVM input ready',10,0
keylabel: db 'AVM key pass',10,0
tablabel: db 'AVM tab pass',10,0
spacelabel: db 'AVM space pass',10,0
mouselabel: db 'AVM mouse ',0
times 510-($-$$) db 0
dw 0xaa55
times 512*63 db 0
