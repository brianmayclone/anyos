#!/bin/bash
# Build the failing test drivers: build.sh OUTPUT_FOLDER
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd); out=$1; mkdir -p "$out"
printf 'LIBRARY storport.sys\nEXPORTS\nStorPortInitialize\nFunctionThatDoesNotExist\n' > "$out/storport.def"
llvm-dlltool -m i386:x86-64 -d "$out/storport.def" -l "$out/storport.lib"
for name in faulty missing; do
	flag=; [ $name = missing ] && flag=-DMISSING
	clang --target=x86_64-pc-windows-msvc -O1 -ffreestanding -fno-stack-protector -w $flag -c "$here/faulty.c" -o "$out/$name.obj"
	lld-link /driver /subsystem:native /entry:DriverEntry /nodefaultlib /dynamicbase /out:"$out/$name.sys" "$out/$name.obj" "$out/storport.lib"
done
