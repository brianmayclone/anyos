; AVM firmware regression. Only run with two disposable test images.
; The boot CD writes an MBR to disk 0 and markers 4 GiB apart on disk 1.
; The installed MBR must read both independently after a reboot.
%define LOWER_LBA 0x410000
%define UPPER_LBA (LOWER_LBA + 0x800000)
bits 16
org 0x7c00
xor ax, ax
mov ds, ax
mov es, ax
cld
%ifdef INSTALL
cmp dl, 0xe0
jne failed
mov dl, 0x80
mov si, dap
mov ax, 0x4300
int 0x13
jc failed
mov dl, 0x81
mov word [dap+4], 0x8000
mov dword [dap+8], LOWER_LBA
mov si, dap
mov ax, 0x4300
int 0x13
jc failed
mov dl, 0x81
mov word [dap+4], 0x8200
mov dword [dap+8], UPPER_LBA
mov si, dap
mov ax, 0x4300
int 0x13
jc failed
%else
cmp dl, 0x80
jne failed
mov dl, 0x81
mov si, dap
mov ah, 0x42
int 0x13
jc failed
cmp dword [0x8000], 'AVM2'
jne failed
mov dl, 0x81
mov dword [dap+8], UPPER_LBA
mov si, dap
mov ah, 0x42
int 0x13
jc failed
cmp dword [0x8000], 'AVM6'
jne failed
%endif
mov si, success
jmp print
failed:
mov si, failure
print:
lodsb
test al, al
jz shutdown
out 0xe9, al
jmp print
shutdown:
%ifdef INSTALL
mov dx, 0xcf9
mov al, 6
out dx, al
%endif
mov dx, 0xb004
mov ax, 0x2000
out dx, ax
cli
hlt

align 4
dap: db 0x10,0
dw 1
%ifdef INSTALL
dw 0x7e00,0
dq 0
success: db 'AVM INSTALL PASS',10,0
%else
dw 0x8000,0
dq LOWER_LBA
success: db 'AVM DISK PASS',10,0
%endif
failure: db 'AVM DISK FAILURE',10,0
times 510-($-$$) db 0
dw 0xaa55
%ifdef INSTALL
incbin "system.bin"
db 'AVM2'
times 1536-($-$$) db 0
db 'AVM6'
times 2048-($-$$) db 0
%endif
