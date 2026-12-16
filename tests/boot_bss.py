#!/usr/bin/env python3
"""Exercise the actual x86-64 early-boot BSS clear loop on a Linux host."""

from pathlib import Path
import subprocess
import tempfile

root = Path(__file__).resolve().parents[1]
source = (root / "kernel/asm/x86/boot.asm").read_text()
body = source.split("\nhigher_half_entry:", 1)[1].split("    mov rsp, _boot_stack_top", 1)[0]
# Supply the two linker symbols in caller-saved registers. The real boot
# code has to keep the boot information pointer in RSI intact.
assembly = """bits 64
section .text
global clear
%define _bss_start r8
%define _bss_end rdx
clear:
    mov r8, rdi
""" + body + """
    mov rax, rsi
    ret
section .note.GNU-stack noalloc noexec nowrite progbits
"""
harness = r"""
#include <stdint.h>
#include <stdio.h>
#include <string.h>
extern uintptr_t clear(unsigned char *, uintptr_t, unsigned char *);

int main(void) {
    unsigned char mem[8192 + 64];
    const uintptr_t sentinel = 0x1234567887654321;
    for (int n = 0; n <= 8192; ++n) {
        memset(mem, 0xa5, sizeof mem);
        unsigned char *start = &mem[32];
        if (clear(start, sentinel, start+n) != sentinel) return 2;
        for (int i = 0; i < (int)sizeof mem; ++i) {
            unsigned char expected = i >= 32 && i < n+32 ? 0 : 0xa5;
            if (mem[i] != expected) {
                fprintf(stderr, "BSS length %d, bad offset %d\n", n, i-32);
                return 1;
            }
        }
    }
    puts("BSS_OK lengths=8193 guards=32");
}
"""
with tempfile.TemporaryDirectory() as work:
    (Path(work) / "clear.asm").write_text(assembly)
    (Path(work) / "main.c").write_text(harness)
    subprocess.run(["nasm", "-f", "elf64", "clear.asm", "-o", "clear.o"], cwd=work, check=True)
    subprocess.run(["cc", "-O2", "main.c", "clear.o", "-o", "test"], cwd=work, check=True)
    subprocess.run(["./test"], cwd=work, check=True)
