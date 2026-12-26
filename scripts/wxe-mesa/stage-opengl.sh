#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Put the 64-bit OpenGL provider into a system root, building it when needed.
#   stage-opengl.sh --check          can this machine provide it?
#   stage-opengl.sh SYSROOT WORKDIR  build or reuse it, then copy
# Finished builds live in ANYOS_CACHE (default ~/.cache/anyos), named after
# the sources, patches and flags they were made from.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
. "$here/mingw-names.sh"
id=$(cd "$here" && sha256sum build.sh mingw64.ini virpipe.patch wxe_pipe.h | sha256sum | cut -c1-32)
store=${ANYOS_CACHE:-${XDG_CACHE_HOME:-$HOME/.cache}/anyos}/wxe-opengl/$id
files=(opengl32.dll wxe_gallium_wgl.dll license.rst)

intact() {
    [[ -f $store/SHA256SUMS ]] && (cd "$store" && sha256sum --check --status SHA256SUMS)
}
export PYTHONDONTWRITEBYTECODE=1
if [[ $1 == --check ]]; then
    intact && exit
    python3 "$here/../prebuilt.py" has "wxe-opengl-$id" && exit
    missing=()
    for tool in x86_64-w64-mingw32-{gcc-posix,g++-posix,windres,strip} meson ninja bison flex curl patch xz; do
        case $tool in
            *-posix) posix_compiler "$tool" ;;
            *) command -v "$tool" ;;
        esac >/dev/null || missing+=("$tool")
    done
    python3 -c 'import mako, yaml, packaging' 2>/dev/null || missing+=(python3-mako python3-yaml python3-packaging)
    ((${#missing[@]} == 0)) && exit
    echo "missing ${missing[*]}. On Debian and Ubuntu install gcc-mingw-w64-x86-64-posix" \
        "g++-mingw-w64-x86-64-posix meson bison flex python3-mako python3-yaml python3-packaging." >&2
    exit 1
fi

sysroot=$1
intact || python3 "$here/../prebuilt.py" fetch "wxe-opengl-$id" "$store" || true
if ! intact; then
    ANYOS_PREBUILT=0 bash "$0" --check  # it names missing tools
    mkdir -p "$2"
    link_posix_names "$2/names" x86_64-w64-mingw32-{gcc,g++}-posix
    work=$(cd "$2" && pwd)/$id
    PYTHONDONTWRITEBYTECODE=1 python3 "$here/../fetch_source.py" "$work" mesa
    WXE_WGL_DRIVER=virgl bash "$here/build.sh" "$work"
    x86_64-w64-mingw32-strip "$work"/provider/{opengl32,wxe_gallium_wgl}.dll
    mkdir -p "$(dirname "$store")"
    # Publish the complete directory at once. Another build may do the same.
    part=$(mktemp -d "$store.XXXXXXXX")
    trap 'rm -rf "$part"' EXIT
    cp "$work"/provider/{opengl32,wxe_gallium_wgl}.dll "$work/mesa-25.0.7/docs/license.rst" "$part/"
    (cd "$part" && sha256sum "${files[@]}" >SHA256SUMS)
    [[ ! -e $store ]] || intact || rm -rf "$store"
    mv -T "$part" "$store" 2>/dev/null || intact
    python3 "$here/../prebuilt.py" offer "wxe-opengl-$id" "$store"
fi
install -D -m 644 "$store/license.rst" "$sysroot/System/share/licenses/mesa/opengl.rst"
for file in opengl32 wxe_gallium_wgl; do
    python3 "$here/place_dll.py" "$store/$file.dll" "$sysroot/System/share/wxe/$file.dll"
done
echo "$id" >"$sysroot/System/share/wxe/opengl.id"
