#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Put the Direct3D 11 provider for 32-bit programs into a system root, building it when needed.
#   stage-d3d11-32.sh --check          can this machine provide it?
#   stage-d3d11-32.sh SYSROOT WORKDIR  build or reuse it, then copy
# Finished builds live in ANYOS_CACHE (default ~/.cache/anyos), named after
# the sources, patches and flags they were made from.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
. "$here/mingw-names.sh"
id=$(cd "$here" && sha256sum build-d3d11-32.sh build-d3d11.sh build-venus.sh mingw32.ini venus.patch \
    vn_renderer_wxe.c wxe_memory.h wxe_semaphore.h venus.json dxvk.patch dxvk-memory.patch | sha256sum | cut -c1-32)
store=${ANYOS_CACHE:-${XDG_CACHE_HOME:-$HOME/.cache}/anyos}/wxe-d3d11-32/$id
files=(d3d11_32.dll dxgi_32.dll vulkan_32.dll dxvk.txt mesa.rst)

intact() {
    [[ -f $store/SHA256SUMS ]] && (cd "$store" && sha256sum --check --status SHA256SUMS)
}
export PYTHONDONTWRITEBYTECODE=1
if [[ $1 == --check ]]; then
    intact && exit
    python3 "$here/../prebuilt.py" has "wxe-d3d11-32-$id" && exit
    missing=()
    for tool in i686-w64-mingw32-{gcc-posix,g++-posix,windres,strip} glslangValidator \
        meson ninja bison flex curl patch xz; do
        case $tool in
            *-posix) posix_compiler "$tool" ;;
            *) command -v "$tool" ;;
        esac >/dev/null || missing+=("$tool")
    done
    python3 -c 'import mako, yaml, packaging' 2>/dev/null || missing+=(python3-mako python3-yaml python3-packaging)
    ((${#missing[@]} == 0)) && exit
    echo "missing ${missing[*]}. On Debian and Ubuntu install gcc-mingw-w64-i686-posix" \
        "g++-mingw-w64-i686-posix glslang-tools meson bison flex python3-mako python3-yaml python3-packaging." >&2
    exit 1
fi

sysroot=$1
intact || python3 "$here/../prebuilt.py" fetch "wxe-d3d11-32-$id" "$store" || true
if ! intact; then
    ANYOS_PREBUILT=0 bash "$0" --check  # it names missing tools
    mkdir -p "$2"
    link_posix_names "$2/names" i686-w64-mingw32-{gcc,g++}-posix
    work=$(cd "$2" && pwd)/$id
    PYTHONDONTWRITEBYTECODE=1 python3 "$here/../fetch_source.py" "$(dirname "$(dirname "$store")")/wxe-d3d11" mesa
    bash "$here/build-d3d11-32.sh" "$work"
    mkdir -p "$(dirname "$store")"
    # Publish the complete directory at once. Another build may do the same.
    part=$(mktemp -d "$store.XXXXXXXX")
    trap 'rm -rf "$part"' EXIT
    cp "${files[@]/#/$work/provider/}" "$part/"
    (cd "$part" && sha256sum "${files[@]}" >SHA256SUMS)
    [[ ! -e $store ]] || intact || rm -rf "$store"
    mv -T "$part" "$store" 2>/dev/null || intact
    python3 "$here/../prebuilt.py" offer "wxe-d3d11-32-$id" "$store"
fi
licenses=$sysroot/System/share/licenses
install -D -m 644 "$store/dxvk.txt" "$licenses/dxvk/LICENSE-32"
install -D -m 644 "$store/mesa.rst" "$licenses/mesa/venus32.rst"
for file in d3d11_32.dll dxgi_32.dll vulkan_32.dll; do
    install -D -m 644 "$store/$file" "$sysroot/System/share/wxe/$file"
done
echo "$id" >"$sysroot/System/share/wxe/d3d11_32.id"
