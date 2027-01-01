#!/usr/bin/env bash
# Compile the two client probes for a specific guest mode.
set -euo pipefail
out=${1:?output directory}
mkdir -p "$out"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
mode=("-DSCREEN_W=${2:-1024}" "-DSCREEN_H=${3:-768}" "-DDPI=${4:-96}")
cc -std=c11 -D_DEFAULT_SOURCE -O2 "${mode[@]}" "$(dirname "$0")/linux_dpi.c" -lxcb -o "$out/xdpi"
library() {
    local dll=$1
    shift
    { printf 'LIBRARY %s.dll\nEXPORTS\n' "$dll"; printf ' %s\n' "$@"; } > "$tmp/$dll.def"
    llvm-dlltool -m i386:x86-64 -d "$tmp/$dll.def" -l "$tmp/$dll.lib"
}
library kernel32 ExitProcess WriteFile GetStdHandle Sleep LoadLibraryA GetProcAddress OpenProcess GetCurrentProcessId CloseHandle \
    CreateThread WaitForSingleObject GetExitCodeThread
library shcore GetProcessDpiAwareness
library user32 GetSystemMetrics GetSystemMetricsForDpi GetDpiForSystem GetDpiForWindow \
    SetProcessDPIAware SetProcessDpiAwarenessContext IsProcessDPIAware \
    SetThreadDpiAwarenessContext SetThreadDpiHostingBehavior \
    GetThreadDpiAwarenessContext GetThreadDpiHostingBehavior GetWindowDpiAwarenessContext \
    GetAwarenessFromDpiAwarenessContext AreDpiAwarenessContextsEqual IsValidDpiAwarenessContext GetDesktopWindow GetDC ReleaseDC \
    RegisterClassExA CreateWindowExA GetClientRect PostQuitMessage \
    CreateDialogIndirectParamW GetDlgItem SendMessageW GetDialogBaseUnits MapDialogRect DestroyWindow
library gdi32 GetDeviceCaps SetDIBitsToDevice GetObjectW CreateCompatibleDC SelectObject GetTextExtentPoint32W DeleteDC
cat > "$tmp/app.manifest" <<'XML'
<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <application xmlns="urn:schemas-microsoft-com:asm.v3">
    <windowsSettings>
      <dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">system</dpiAwareness>
    </windowsSettings>
  </application>
</assembly>
XML
printf '1 24 "%s/app.manifest"\n' "$tmp" > "$tmp/app.rc"
llvm-rc /fo "$tmp/dpi.res" "$tmp/app.rc"
for app in wdpi wmanifest wshcore; do
    defines=()
    extra=()
    if [[ $app = wshcore ]]; then
        defines+=(-DDPI_SHCORE)
    fi
    if [[ $app = wmanifest ]]; then
        defines+=(-DDPI_MANIFEST)
        extra+=("$tmp/dpi.res")
    fi
    clang --target=x86_64-pc-windows-msvc -O2 -ffreestanding -fno-stack-protector \
        "${mode[@]}" "${defines[@]}" -c "$(dirname "$0")/windows_dpi.c" -o "$tmp/dpi.obj"
    lld-link /entry:mainCRTStartup /subsystem:console /nodefaultlib /out:"$out/$app.exe" \
        "$tmp/dpi.obj" "$tmp/"*.lib "${extra[@]}"
done
