#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Put the Direct3D 9 provider into a system root, building it when needed.
#   stage-nine.sh --check          can this machine provide it?
#   stage-nine.sh SYSROOT WORKDIR  build or reuse it, then copy
# Finished builds live in ANYOS_CACHE (default ~/.cache/anyos), named after
# the sources, patches and flags they were made from.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
. "$here/mingw-names.sh"
id=$(cd "$here" && sha256sum build-nine.sh mingw32.ini virpipe.patch nine.patch wxe_d3d9.c \
    wxe_present.h wxe_pipe.h wxe_surface_dc.c wxe_surface_dc.h | sha256sum | cut -c1-32)
store=${ANYOS_CACHE:-${XDG_CACHE_HOME:-$HOME/.cache}/anyos}/wxe-d3d9/$id

intact() {
    [[ -f $store/SHA256SUMS ]] && (cd "$store" && sha256sum --check --status SHA256SUMS)
}
export PYTHONDONTWRITEBYTECODE=1
if [[ $1 == --check ]]; then
    intact && exit
    python3 "$here/../prebuilt.py" has "wxe-d3d9-$id" && exit
    missing=()
    for tool in i686-w64-mingw32-gcc-posix i686-w64-mingw32-g++-posix meson ninja bison flex curl patch xz; do
        case $tool in
            *-posix) posix_compiler "$tool" ;;
            *) command -v "$tool" ;;
        esac >/dev/null || missing+=("$tool")
    done
    python3 -c 'import mako, yaml, packaging' 2>/dev/null || missing+=(python3-mako python3-yaml python3-packaging)
    ((${#missing[@]} == 0)) && exit
    echo "missing ${missing[*]}. On Debian and Ubuntu install gcc-mingw-w64-i686-posix" \
        "g++-mingw-w64-i686-posix meson bison flex python3-mako python3-yaml python3-packaging." >&2
    exit 1
fi

sysroot=$1
intact || python3 "$here/../prebuilt.py" fetch "wxe-d3d9-$id" "$store" || true
if ! intact; then
    ANYOS_PREBUILT=0 bash "$0" --check  # it names missing tools
    mkdir -p "$2"
    link_posix_names "$2/names" i686-w64-mingw32-{gcc,g++}-posix
    work=$(cd "$2" && pwd)/$id
    PYTHONDONTWRITEBYTECODE=1 python3 "$here/../fetch_source.py" "$work" mesa
    bash "$here/build-nine.sh" "$work"
    mkdir -p "$(dirname "$store")"
    # Publish the complete directory at once. Another build may do the same.
    part=$(mktemp -d "$store.XXXXXXXX")
    trap 'rm -rf "$part"' EXIT
    cp "$work/provider/d3d9.dll" "$work/mesa-25.0.7/docs/license.rst" "$part/"
    (cd "$part" && sha256sum d3d9.dll license.rst >SHA256SUMS)
    [[ ! -e $store ]] || intact || rm -rf "$store"
    mv -T "$part" "$store" 2>/dev/null || intact
    python3 "$here/../prebuilt.py" offer "wxe-d3d9-$id" "$store"
fi
install -D -m 644 "$store/license.rst" "$sysroot/System/share/licenses/mesa/license.rst"
install -D -m 644 "$store/d3d9.dll" "$sysroot/System/share/wxe/d3d9.dll"
echo "$id" >"$sysroot/System/share/wxe/d3d9.id"
