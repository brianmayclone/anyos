#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# usage: build-pe-focus.sh PE32.exe PE32+.exe [focus|--clip|dialog|dialog-key|dialog-post|dialog-space|dialog-manual|dialog-group|dialog-arrows|dialog-arrows-key|dialog-arrows-manual|dialog-arrows-label|dialog-arrows-tab|dialog-arrows-tab-key|dialog-arrows-tab-space|dialog-arrows-tab-alt]
set -euo pipefail
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
declare -A names=(
    [kernel32]='ExitProcess@4 GetModuleHandleW@4'
    [user32]='RegisterClassW@4 CreateWindowExW@48 DefWindowProcW@16 DestroyWindow@4 IsWindow@4 SetFocus@4 GetFocus@0'
)
flags=()
probe=windows_focus.c
case ${3:-focus} in
    focus) ;;
    dialog-arrows|dialog-arrows-key|dialog-arrows-manual|dialog-arrows-label|dialog-arrows-tab|dialog-arrows-tab-key|dialog-arrows-tab-space|dialog-arrows-tab-alt)
        probe=windows_dialog_arrows.c
        if [[ $3 == dialog-arrows-tab* ]]; then
            flags=(-DTEST_ARROW_TAB)
            if [[ $3 == dialog-arrows-tab-space ]]; then flags+=(-DTEST_TAB_SPACE); fi
            if [[ $3 == dialog-arrows-tab-alt ]]; then flags+=(-DTEST_TAB_ALT); fi
            names[user32]+=' GetWindowLongW@8 GetNextDlgTabItem@12'
        fi
        if [[ $3 != dialog-arrows && $3 != dialog-arrows-tab ]]; then
            flags+=(-DTEST_ARROW_KEYS)
            if [[ $3 == dialog-arrows-manual ]]; then flags+=(-DTEST_MANUAL); fi
            if [[ $3 == dialog-arrows-label ]]; then
                flags+=(-DTEST_LABEL)
                names[user32]+=' IsWindowVisible@4 IsWindowEnabled@4 ShowWindow@8'
            fi
            names[kernel32]+=' Sleep@4 GetTickCount@0'
            names[user32]+=' PeekMessageW@20 TranslateMessage@4 DispatchMessageW@4'
        fi
        names[kernel32]+=" OutputDebugStringA@4"
        names[user32]+=" CallWindowProcW@20 EnableWindow@8 SendMessageW@16 GetNextDlgGroupItem@12 IsDialogMessageW@8 IsDialogMessageA@8" ;;
    --clip)
        flags=(-DTEST_CLIP)
        names[user32]+=' ClipCursor@4 GetClipCursor@4 ShowCursor@4 SetCursorPos@8 GetCursorPos@4' ;;
    dialog|dialog-key|dialog-post|dialog-space|dialog-manual|dialog-group)
        probe=windows_dialog_enter.c
        names[user32]+=' SendMessageW@16 EnableWindow@8 IsDialogMessageW@8 IsDialogMessageA@8'
        if [[ $3 != dialog ]]; then
            flags=(-DTEST_ENTER_KEY)
            if [[ $3 == dialog-post ]]; then
                flags+=(-DTEST_POST_RETURN)
                names[user32]+=' PostMessageW@16'
            elif [[ $3 == dialog-manual ]]; then
                flags+=(-DTEST_SPACE -DTEST_MANUAL)
            elif [[ $3 == dialog-group ]]; then
                flags+=(-DTEST_SPACE -DTEST_GROUP)
            elif [[ $3 == dialog-space ]]; then
                flags+=(-DTEST_SPACE)
            fi
            names[kernel32]+=' OutputDebugStringA@4 Sleep@4 GetTickCount@0'
            names[user32]+=' PeekMessageW@20 TranslateMessage@4 DispatchMessageW@4'
        fi ;;
    *) echo "unknown focus mode: $3" >&2; exit 2 ;;
esac
for bits in 32 64; do
    if [[ $bits == 32 ]]; then machine=i386 target=i686 link=x86 out=$1; else machine=i386:x86-64 target=x86_64 link=x64 out=$2; fi
    for dll in "${!names[@]}"; do
        list=${names[$dll]}
        if [[ ${3:-focus} == dialog-arrows* && $dll == user32 ]]; then
            if [[ $bits == 64 ]]; then list+=" SetWindowLongPtrW"; else list+=" SetWindowLongW@12"; fi
        fi
        if [[ $bits == 64 ]]; then list=$(sed 's/@[0-9]*//g' <<<"$list"); fi
        printf '%s\n' "LIBRARY $dll.dll" EXPORTS $list >"$tmp/$dll.def"
        llvm-dlltool -m $machine -k -d "$tmp/$dll.def" -l "$tmp/$dll.lib"
    done
    clang "${flags[@]}" --target=$target-pc-windows-msvc -O1 -ffreestanding -fno-stack-protector -fno-builtin -fshort-wchar -mno-stack-arg-probe \
        -Wall -Wextra -Wno-missing-field-initializers -Wno-missing-braces -Wno-int-conversion -Werror -c "$(dirname "$0")/$probe" -o "$tmp/main.obj"
    lld-link /machine:$link /safeseh:no /nodefaultlib /entry:mainCRTStartup /subsystem:windows /out:"$out" "$tmp/main.obj" "$tmp"/*.lib
done
