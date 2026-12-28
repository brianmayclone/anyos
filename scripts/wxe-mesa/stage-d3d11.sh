#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Put the Direct3D 11 provider into a system root, building it when needed.
#   stage-d3d11.sh --check          can this machine provide it?
#   stage-d3d11.sh SYSROOT WORKDIR  build or reuse it, then copy
# Finished builds live in ANYOS_CACHE (default ~/.cache/anyos), named after
# the sources, patches and flags they were made from.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
. "$here/mingw-names.sh"
id=$(cd "$here" && sha256sum build-d3d11.sh mingw64.ini lavapipe.patch disk_cache_windows.c dxvk.patch llvm-config.sh \
    build-venus.sh venus.patch venus.json vn_renderer_wxe.c wxe_memory.h wxe_semaphore.h | sha256sum | cut -c1-32)
store=${ANYOS_CACHE:-${XDG_CACHE_HOME:-$HOME/.cache}/anyos}/wxe-d3d11/$id
files=(wxe-d3d11.dll wxe-vulkan.dll wxe-vulkan-card.dll dxvk.txt mesa.rst llvm.txt)

intact() {
    [[ -f $store/SHA256SUMS ]] && (cd "$store" && sha256sum --check --status SHA256SUMS)
}
export PYTHONDONTWRITEBYTECODE=1
if [[ $1 == --check ]]; then
    intact && exit
    python3 "$here/../prebuilt.py" has "wxe-d3d11-$id" && exit
    missing=()
    for tool in x86_64-w64-mingw32-{gcc-posix,g++-posix,windres,strip} glslangValidator \
        cmake meson ninja bison flex curl patch xz; do
        case $tool in
            *-posix) posix_compiler "$tool" ;;
            *) command -v "$tool" ;;
        esac >/dev/null || missing+=("$tool")
    done
    python3 -c 'import mako, yaml, packaging' 2>/dev/null || missing+=(python3-mako python3-yaml python3-packaging)
    ((${#missing[@]} == 0)) && exit
    echo "missing ${missing[*]}. On Debian and Ubuntu install gcc-mingw-w64-x86-64-posix" \
        "g++-mingw-w64-x86-64-posix glslang-tools meson bison flex python3-mako python3-yaml python3-packaging." >&2
    exit 1
fi

sysroot=$1
intact || python3 "$here/../prebuilt.py" fetch "wxe-d3d11-$id" "$store" || true
if ! intact; then
    ANYOS_PREBUILT=0 bash "$0" --check  # it names missing tools
    mkdir -p "$2"
    link_posix_names "$2/names" x86_64-w64-mingw32-{gcc,g++}-posix
    work=$(cd "$2" && pwd)/$id
    PYTHONDONTWRITEBYTECODE=1 python3 "$here/../fetch_source.py" "$(dirname "$store")" mesa llvm
    bash "$here/build-d3d11.sh" "$work"
    mkdir -p "$(dirname "$store")"
    # Publish the complete directory at once. Another build may do the same.
    part=$(mktemp -d "$store.XXXXXXXX")
    trap 'rm -rf "$part"' EXIT
    cp "${files[@]/#/$work/provider/}" "$part/"
    (cd "$part" && sha256sum "${files[@]}" >SHA256SUMS)
    [[ ! -e $store ]] || intact || rm -rf "$store"
    mv -T "$part" "$store" 2>/dev/null || intact
    python3 "$here/../prebuilt.py" offer "wxe-d3d11-$id" "$store"
fi
licenses=$sysroot/System/share/licenses
install -D -m 644 "$store/dxvk.txt" "$licenses/dxvk/LICENSE"
install -D -m 644 "$store/mesa.rst" "$licenses/mesa/lavapipe.rst"
install -D -m 644 "$store/llvm.txt" "$licenses/llvm/LICENSE.TXT"
python3 "$here/place_dll.py" "$store/wxe-d3d11.dll" "$sysroot/System/share/wxe/d3d11.dll"
python3 "$here/place_dll.py" "$store/wxe-vulkan.dll" "$sysroot/System/share/wxe/vulkan.dll"
python3 "$here/place_dll.py" "$store/wxe-vulkan-card.dll" "$sysroot/System/share/wxe/vulkan_card.dll"
echo "$id" >"$sysroot/System/share/wxe/d3d11.id"
