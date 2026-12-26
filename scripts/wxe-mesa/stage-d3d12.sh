#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Put the Direct3D 12 provider into a system root, building it when needed.
#   stage-d3d12.sh --check          can this machine provide it?
#   stage-d3d12.sh SYSROOT WORKDIR  build or reuse it, then copy
# Finished builds live in ANYOS_CACHE (default ~/.cache/anyos), named after
# the sources, patches and flags they were made from.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
. "$here/mingw-names.sh"
id=$(cd "$here" && sha256sum build-d3d12.sh mingw64.ini vkd3d.patch | sha256sum | cut -c1-32)
store=${ANYOS_CACHE:-${XDG_CACHE_HOME:-$HOME/.cache}/anyos}/wxe-d3d12/$id
files=(d3d12.dll d3d12core.dll vkd3d-proton.txt dxil-spirv.txt dxbc-spirv.txt)

intact() {
    [[ -f $store/SHA256SUMS ]] && (cd "$store" && sha256sum --check --status SHA256SUMS)
}
export PYTHONDONTWRITEBYTECODE=1
if [[ $1 == --check ]]; then
    intact && exit
    python3 "$here/../prebuilt.py" has "wxe-d3d12-$id" && exit
    missing=()
    for tool in x86_64-w64-mingw32-{gcc-posix,g++-posix,windres,strip,widl} glslangValidator \
        meson ninja curl patch; do
        case $tool in
            *-posix) posix_compiler "$tool" ;;
            *) command -v "$tool" ;;
        esac >/dev/null || missing+=("$tool")
    done
    ((${#missing[@]} == 0)) && exit
    echo "missing ${missing[*]}. On Debian and Ubuntu install gcc-mingw-w64-x86-64-posix" \
        "g++-mingw-w64-x86-64-posix mingw-w64-tools glslang-tools meson." >&2
    exit 1
fi

sysroot=$1
intact || python3 "$here/../prebuilt.py" fetch "wxe-d3d12-$id" "$store" || true
if ! intact; then
    ANYOS_PREBUILT=0 bash "$0" --check  # it names missing tools
    mkdir -p "$2"
    link_posix_names "$2/names" x86_64-w64-mingw32-{gcc,g++}-posix
    work=$(cd "$2" && pwd)/$id
    bash "$here/build-d3d12.sh" "$work"
    mkdir -p "$(dirname "$store")"
    # Publish the complete directory at once. Another build may do the same.
    part=$(mktemp -d "$store.XXXXXXXX")
    trap 'rm -rf "$part"' EXIT
    cp "${files[@]/#/$work/provider/}" "$part/"
    (cd "$part" && sha256sum "${files[@]}" >SHA256SUMS)
    [[ ! -e $store ]] || intact || rm -rf "$store"
    mv -T "$part" "$store" 2>/dev/null || intact
    python3 "$here/../prebuilt.py" offer "wxe-d3d12-$id" "$store"
fi
licenses=$sysroot/System/share/licenses
install -D -m 644 "$store/vkd3d-proton.txt" "$licenses/vkd3d-proton/LICENSE"
install -D -m 644 "$store/dxil-spirv.txt" "$licenses/dxil-spirv/LICENSE.MIT"
install -D -m 644 "$store/dxbc-spirv.txt" "$licenses/dxbc-spirv/LICENSE"
python3 "$here/place_dll.py" "$store/d3d12.dll" "$sysroot/System/share/wxe/d3d12.dll"
python3 "$here/place_dll.py" "$store/d3d12core.dll" "$sysroot/System/share/wxe/d3d12core.dll"
echo "$id" >"$sysroot/System/share/wxe/d3d12.id"
