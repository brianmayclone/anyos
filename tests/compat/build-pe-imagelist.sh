#!/usr/bin/env bash
# Build the icon list probes for both PE architectures without a Windows SDK.
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
make_imports() {
    local dll=$1
    shift
    {
        printf 'LIBRARY %s.dll\nEXPORTS\n' "$dll"
        if [[ $machine == x86 ]]; then
            printf ' %s\n' "$@"
        else
            printf ' %s\n' "${@%@*}"
        fi
    } > "$work/$dll.def"
    llvm-dlltool -m "$arch" -k -d "$work/$dll.def" -l "$work/$dll.lib"
}
build_imagelist() {
    local out=$1 target=$2 machine=$3 arch=$4
    make_imports kernel32 GetModuleHandleA@4 ExitProcess@4 GetProcAddress@8 LoadLibraryA@4
    local -a bitmap=()
    if [[ $machine == x64 ]]; then
        bitmap=(LoadBitmapA@8 LoadBitmapW@8)
        make_imports gdi32 GetObjectW@12 DeleteObject@4
    fi
    make_imports user32 LoadImageW@24 DestroyIcon@4 "${bitmap[@]}"
    make_imports comctl32 ImageList_Create@20 ImageList_GetIconSize@12 ImageList_GetImageCount@4 \
        ImageList_ReplaceIcon@12 ImageList_GetIcon@12 ImageList_Remove@8 ImageList_SetIconSize@12 ImageList_Destroy@4
    if [[ $machine == x86 ]]; then
        printf ' LoadIconWithScaleDown@20 @381 NONAME\n' >> "$work/comctl32.def"
    else
        printf ' LoadIconWithScaleDown @381 NONAME\n' >> "$work/comctl32.def"
    fi
    llvm-dlltool -m "$arch" -k -d "$work/comctl32.def" -l "$work/comctl32.lib"
    llvm-rc /fo "$work/icons.res" "$(dirname "$0")/windows_icons.rc"
    clang --target="$target-pc-windows-msvc" -O2 -ffreestanding -fno-stack-protector \
        -Wall -Wextra -Werror -c "$(dirname "$0")/windows_imagelist.c" -o "$work/imagelist.obj"
    lld-link /machine:"$machine" /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$out" \
        "$work/imagelist.obj" "$work/icons.res" "$work"/*.lib
}
build_imagelist "$1" i686 x86 i386
if [[ -n ${2:-} ]]; then
    build_imagelist "$2" x86_64 x64 i386:x86-64
fi
