#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# usage: build-pe-cpp-exceptions.sh [OUT_VCRUNTIME [OUT_MSVCRT]]
# The same test with the C++ runtime of new and of old programs, 64 bit.
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
library() { # NAME EXPORT...
    local name=$1
    shift
    { printf 'LIBRARY %s.dll\nEXPORTS\n' "$name"; printf '%s\n' "$@"; } >"$work/$name.def"
    llvm-dlltool -m i386:x86-64 -d "$work/$name.def" -l "$work/$name.lib"
}
library kernel32 ExitProcess GetCommandLineA
library vcruntime140 __CxxFrameHandler3 _CxxThrowException
library msvcrt __CxxFrameHandler _CxxThrowException
# The vtable that type descriptors point to. Nobody calls it here.
printf '.globl "??_7type_info@@6B@"\n.data\n"??_7type_info@@6B@": .quad 0\n' >"$work/type.s"
clang --target=x86_64-pc-windows-msvc -c "$work/type.s" -o "$work/type.obj"
clang++ --target=x86_64-pc-windows-msvc -std=c++17 -O1 -fexceptions -fcxx-exceptions -ffreestanding -fno-threadsafe-statics \
    -fno-stack-protector -mno-stack-arg-probe -Wall -Wextra -Werror -Wno-exceptions \
    -c "$(dirname "$0")/windows_cpp_exceptions.cpp" -o "$work/test.obj"
link() { lld-link /machine:x64 /nodefaultlib /entry:mainCRTStartup /subsystem:console "$@" "$work/test.obj" "$work/type.obj" "$work/kernel32.lib"; }
link /out:"${1:-cppexceptions.exe}" "$work/vcruntime140.lib"
link /out:"${2:-cppexceptions-old.exe}" /alternatename:__CxxFrameHandler3=__CxxFrameHandler "$work/msvcrt.lib"
