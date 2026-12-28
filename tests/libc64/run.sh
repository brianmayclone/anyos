#!/usr/bin/env bash
# Runs a C program of this directory in a small VM. Needs a build: ninja -C build kernel bootx64.efi image
# Usage: tests/libc64/run.sh PROGRAM.c LOG [options of tests/drivers/module_boot.py]
set -euo pipefail
root=$(cd "$(dirname "$0")/../.." && pwd)
program=$1 log=$2; shift 2
work=$(mktemp -d); trap 'rm -r "$work"' EXIT
lib=$root/libs/libc64
make -s -C "$lib"
clang --target=x86_64-unknown-none-elf -ffreestanding -nostdlib -nostdinc -fno-builtin -fno-stack-protector -O2 -Wall \
    -I "$lib/include" -c "$root/tests/libc64/$program" -o "$work/threads.o"
clang --target=x86_64-unknown-none-elf -nostdlib -static -fuse-ld=lld -T "$lib/link.ld" \
    "$lib/obj/crt0.o" "$lib/obj/crti.o" "$work/threads.o" "$lib/libc64.a" "$lib/obj/crtn.o" -o "$work/threads"
# The only program of the test system is started in place of the console.
python3 "$root/tests/drivers/module_boot.py" --no-module --file "$work/threads=System/bin/textmode_console" --log "$log" "$@"
