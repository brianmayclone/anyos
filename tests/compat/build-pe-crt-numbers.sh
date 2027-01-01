#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Usage: build-pe-crt-numbers.sh OUTDIR (cn32.exe and cn64.exe)
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
for bits in 32 64; do
    if [[ $bits == 32 ]]; then target=i686 machine=x86 arch=i386; else target=x86_64 machine=x64 arch=i386:x86-64; fi
    library() { # name exports...
        local names=("${@:2}")
        if [[ $bits == 64 ]]; then names=("${names[@]%@*}"); fi
        printf '%s\n' "LIBRARY $1.dll" EXPORTS "${names[@]}" >"$work/$1.def"
        llvm-dlltool -m "$arch" -k -d "$work/$1.def" -l "$work/$1.lib"
    }
    library ucrtbase _fpreset ilogb ilogbf remainderf fegetround fesetround nearbyint llabs _ltow _time32 _time64 _localtime32 _gmtime32 _mktime32 _difftime32 _crt_at_quick_exit quick_exit
    library mfreadwrite MFCreateSourceReaderFromURL@12
    library mfplay MFPCreateMediaPlayer@24
    library mfplat MFCreateMediaType@4 MFStartup@8 MFShutdown@0 MFCreateAttributes@8
    library oledlg OleUIInsertObjectW@4
    library kernel32 ExitProcess@4
    clang --target="$target-pc-windows-msvc" -Os -ffreestanding -fno-builtin -fno-stack-protector -Wall -Wextra -Werror \
        -c "$(dirname "$0")/windows_crt_numbers.c" -o "$work/test.obj"
    lld-link "/machine:$machine" /nodefaultlib /entry:mainCRTStartup /subsystem:console /safeseh:no \
        "/out:$1/cn$bits.exe" "$work/test.obj" "$work"/{ucrtbase,mfreadwrite,mfplay,mfplat,oledlg,kernel32}.lib
done
