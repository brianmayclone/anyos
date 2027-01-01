; SPDX-License-Identifier: MIT
; Freestanding ELF32 with native Linux i386 system calls and startup vectors.
bits 32
global _start
section .text
_start:
    test esp, 15
    jnz .bad
    cmp dword [esp], 2
    jne .bad
    mov esi, [esp+8]
    cmp dword [esi], 'test'
    jne .bad
    cmp byte [esi+4], 0
    jne .bad
    cmp dword [esp+12], 0
    jne .bad
    lea esi, [esp+16]
    cmp dword [esi], 0
    je .bad
.environment:
    lodsd
    test eax, eax
    jnz .environment
    xor ecx, ecx
.auxv:
    lodsd
    mov edx, [esi]
    add esi, 4
    test eax, eax
    jz .checked
    cmp eax, 4                      ; AT_PHENT
    jne .entry
    cmp edx, 32
    jne .bad
    or ecx, 1
.entry:
    cmp eax, 9                      ; AT_ENTRY
    jne .platform
    cmp edx, _start
    jne .bad
    or ecx, 2
.platform:
    cmp eax, 15                     ; AT_PLATFORM
    jne .auxv
    cmp dword [edx], 'i686'
    jne .bad
    or ecx, 4
    jmp .auxv
.checked:
    cmp ecx, 7
    jne .bad
    mov eax, -1
    int 0x80
    cmp eax, -38                    ; ENOSYS
    jne .bad
    mov eax, 192                    ; mmap2
    xor ebx, ebx
    mov ecx, 8192
    mov edx, 3
    mov esi, 0x22
    mov edi, -1
    xor ebp, ebp
    int 0x80
    cmp eax, -4095
    jae .bad
    mov ebx, eax
    cmp dword [ebx+8188], 0
    jne .bad
    mov dword [ebx+8188], 1
    mov eax, 91                     ; munmap
    int 0x80
    test eax, eax
    jnz .bad
    mov ebx, 1
    mov eax, 254                    ; epoll_create on i386
    int 0x80
    test eax, eax
    js .bad
    mov ebx, eax
    mov eax, 6                      ; close
    int 0x80
    test eax, eax
    jnz .bad
    sub esp, 16
    mov dword [esp+8], 0x12345678   ; time32 must leave the following word untouched
    mov ecx, esp
    mov ebx, 1                      ; CLOCK_MONOTONIC
    mov eax, 265                    ; clock_gettime
    int 0x80
    test eax, eax
    jnz .bad
    cmp dword [esp+8], 0x12345678
    jne .bad
    ; clock_nanosleep(time32) must ignore the following canary. Reject
    ; malformed durations before they reach the scheduler.
    mov dword [esp], 0
    mov dword [esp+4], 1000000000
    mov edx, esp
    xor ecx, ecx
    xor esi, esi
    mov eax, 267
    int 0x80
    cmp eax, -22
    jne .bad
    mov dword [esp+4], 2000000
    mov eax, 267
    int 0x80
    test eax, eax
    jnz .bad
    cmp dword [esp+8], 0x12345678
    jne .bad
    mov ecx, esp
    mov eax, 266                    ; clock_getres
    int 0x80
    test eax, eax
    jnz .bad
    cmp dword [esp+8], 0x12345678
    jne .bad
    mov ebx, esp
    xor ecx, ecx
    mov eax, 78                     ; gettimeofday
    int 0x80
    test eax, eax
    jnz .bad
    cmp dword [esp+8], 0x12345678
    jne .bad
    mov dword [esp], 0
    mov ecx, 129                    ; FUTEX_WAKE_PRIVATE
    mov edx, 1
    mov eax, 240
    int 0x80
    test eax, eax
    jnz .bad
    ; Unsupported framebuffer and IPC layouts still return ENOSYS.
    ; The canary must survive both direct and multiplexed IPC_STAT.
    mov dword [esp], 0x76543210
    xor ebx, ebx
    mov ecx, 0x4602                 ; FBIOGET_FSCREENINFO
    mov edx, esp
    mov eax, 54                     ; ioctl
    int 0x80
    cmp eax, -38
    jne .bad
    mov ebx, -1                     ; invalid fd for both supported lock layouts
    mov ecx, 5                      ; F_GETLK
    mov eax, 55                     ; fcntl
    int 0x80
    cmp eax, -9                     ; EBADF
    jne .bad
    mov ecx, 12                     ; F_GETLK64
    mov eax, 221                    ; fcntl64
    int 0x80
    cmp eax, -9                     ; EBADF
    jne .bad
    xor ebx, ebx
    mov ecx, 0x102                  ; IPC_STAT | IPC_64
    mov eax, 396                    ; shmctl
    int 0x80
    cmp eax, -38
    jne .bad
    mov ebx, 24                     ; SHMCTL
    xor ecx, ecx
    mov edx, 2                      ; IPC_STAT
    mov edi, esp
    mov eax, 117                    ; ipc
    int 0x80
    cmp eax, -38
    jne .bad
    cmp dword [esp], 0x76543210
    jne .bad
    add esp, 16
    ; socketcall passes 32-bit words. Mix the legacy and direct i386
    ; interfaces on one real AF_UNIX pair and check both ends.
    sub esp, 32
    mov ebx, 8                      ; SYS_SOCKETPAIR
    mov ecx, -4                     ; argument array crosses 4 GiB
    mov eax, 102
    int 0x80
    cmp eax, -14
    jne .bad
    mov dword [esp], 1              ; AF_UNIX
    mov dword [esp+4], 1            ; SOCK_STREAM
    mov dword [esp+8], 0
    lea eax, [esp+16]
    mov [esp+12], eax
    mov ecx, esp
    mov eax, 102
    int 0x80
    test eax, eax
    jnz .bad
    mov eax, [esp+16]
    mov [esp], eax
    mov dword [esp+4], msg
    mov dword [esp+8], 4
    mov dword [esp+12], 0
    mov ebx, 9                      ; SYS_SEND
    mov ecx, esp
    mov eax, 102
    int 0x80
    cmp eax, 4
    jne .bad
    mov ebx, [esp+20]
    lea ecx, [esp+24]
    mov edx, 4
    mov esi, 0x40                   ; MSG_DONTWAIT
    xor edi, edi
    xor ebp, ebp
    mov eax, 371                    ; recvfrom
    int 0x80
    cmp eax, 4
    jne .bad
    cmp dword [esp+24], 'LXE_'
    jne .bad
    ; No compat msghdr may wrap past 4 GiB, even with no data ready.
    mov ecx, -24
    mov edx, 0x40                   ; MSG_DONTWAIT
    mov eax, 372                    ; recvmsg
    int 0x80
    cmp eax, -14
    jne .bad
    ; Fork inherits the descriptor table and resumes after INT 0x80.
    mov eax, 2
    int 0x80
    test eax, eax
    js .bad
    jnz .fork_parent
    cmp ebx, [esp+20]
    jne .bad
    mov ebx, [esp+16]
    mov ecx, msg
    mov edx, 4
    mov eax, 4
    int 0x80
    cmp eax, 4
    jne .bad
    mov ebx, 41
    jmp .exit
.fork_parent:
    mov ebx, eax
    lea ecx, [esp+24]
    xor edx, edx
    mov eax, 7                       ; waitpid
    int 0x80
    cmp eax, ebx
    jne .bad
    cmp dword [esp+24], 41 << 8
    jne .bad
    mov ebx, [esp+20]
    mov edx, 4
    mov eax, 3                       ; read from inherited socketpair
    int 0x80
    cmp eax, 4
    jne .bad
    cmp dword [esp+24], 'LXE_'
    jne .bad
    mov eax, 6
    int 0x80
    test eax, eax
    jnz .bad
    mov ebx, [esp+16]
    mov eax, 6
    int 0x80
    test eax, eax
    jnz .bad
    add esp, 32
    ; glibc fork uses i386 clone with ESI=tls and EDI=child_tidptr.
    ; The TID stores must reach different address spaces.
    sub esp, 240
    mov dword [esp], 0
    mov dword [esp+4], 0
    mov ebx, 0x01300011              ; PARENT_SETTID | CHILD_SETTID | CHILD_CLEARTID | SIGCHLD
    xor ecx, ecx
    mov edx, esp
    mov esi, 0x1234abcd
    mov edi, msg                    ; read-only destination must be rejected
    mov ebp, 0x3c3c4d4d
    mov eax, 120
    int 0x80
    cmp eax, -14
    jne .bad
    lea edi, [esp+4]
    mov eax, 120
    int 0x80
    test eax, eax
    js .bad
    jnz .clone_parent
    cmp ebx, 0x01300011
    jne .bad
    test ecx, ecx
    jnz .bad
    cmp edx, esp
    jne .bad
    cmp esi, 0x1234abcd
    jne .bad
    lea eax, [esp+4]
    cmp edi, eax
    jne .bad
    cmp ebp, 0x3c3c4d4d
    jne .bad
    cmp dword [esp], 0
    jne .bad
    mov eax, 224                    ; gettid
    int 0x80
    cmp [esp+4], eax
    jne .bad
    mov ebx, 42
    jmp .exit
.clone_parent:
    cmp [esp], eax
    jne .bad
    cmp dword [esp+4], 0
    jne .bad
    mov dword [esp+216], 0x65432101 ; canary after 72-byte i386 rusage
    mov ebx, 1                      ; P_PID
    mov ecx, eax
    lea edx, [esp+16]
    mov esi, 0x01000004             ; WNOWAIT | WEXITED
    lea edi, [esp+144]
    mov eax, 284                    ; waitid
    int 0x80
    test eax, eax
    jnz .bad
    cmp dword [esp+16], 17          ; SIGCHLD
    jne .bad
    cmp [esp+28], ecx               ; si_pid
    jne .bad
    cmp dword [esp+36], 42          ; si_status
    jne .bad
    mov ebx, ecx
    lea ecx, [esp+8]
    xor edx, edx
    mov esi, edi
    mov eax, 114                    ; wait4 reaps the observed child
    int 0x80
    cmp eax, ebx
    jne .bad
    cmp dword [esp+8], 42 << 8
    jne .bad
    cmp dword [esp+216], 0x65432101
    jne .bad
    mov eax, 7
    int 0x80
    cmp eax, -10                    ; ECHILD
    jne .bad
    add esp, 240
    ; statfs64 has an explicit size and no trailing eight-byte padding.
    sub esp, 96
    mov dword [esp+84], 0x24681357
    mov ebx, proc_path
    mov ecx, 88
    mov edx, esp
    mov eax, 268
    int 0x80
    cmp eax, -22
    jne .bad
    mov ecx, 84
    mov eax, 268
    int 0x80
    test eax, eax
    jnz .bad
    cmp dword [esp], 0x9fa0          ; PROC_SUPER_MAGIC
    jne .bad
    cmp dword [esp+4], 4096
    jne .bad
    cmp dword [esp+56], 255
    jne .bad
    cmp dword [esp+60], 4096
    jne .bad
    cmp dword [esp+84], 0x24681357
    jne .bad
    mov ebx, -1
    mov eax, 269
    int 0x80
    cmp eax, -9                      ; EBADF
    jne .bad
    add esp, 96
    mov eax, 4                      ; write
    mov ebx, 1
    mov ecx, msg
    mov edx, len
    int 0x80
    cmp eax, len
    jne .bad
    mov ebx, 37
    jmp .exit
.bad:
    mov ebx, 99
.exit:
    mov eax, 252                    ; exit_group
    int 0x80
    ud2
section .rodata
msg: db "LXE_I386_OK", 10
len equ $-msg
proc_path: db "/proc/self/status", 0
