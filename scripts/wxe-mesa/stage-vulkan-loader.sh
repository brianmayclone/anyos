#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Put the Vulkan loader into a system root, building it when needed.
#   stage-vulkan-loader.sh --check          can this machine provide it?
#   stage-vulkan-loader.sh SYSROOT WORKDIR  build or reuse it, then copy
# Finished builds live in ANYOS_CACHE (default ~/.cache/anyos), named after
# the sources, patches and flags they were made from.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
. "$here/mingw-names.sh"
id=$(cd "$here" && sha256sum build-vulkan-loader.sh | sha256sum | cut -c1-32)
store=${ANYOS_CACHE:-${XDG_CACHE_HOME:-$HOME/.cache}/anyos}/wxe-vulkan-loader/$id
files=(vulkan-1.dll vulkan-1_32.dll vulkan-loader.txt)

intact() {
    [[ -f $store/SHA256SUMS ]] && (cd "$store" && sha256sum --check --status SHA256SUMS)
}
export PYTHONDONTWRITEBYTECODE=1
if [[ $1 == --check ]]; then
    intact && exit
    python3 "$here/../prebuilt.py" has "wxe-vulkan-loader-$id" && exit
    missing=()
    for tool in {x86_64,i686}-w64-mingw32-{gcc-posix,windres} cmake ninja curl; do
        case $tool in
            *-posix) posix_compiler "$tool" ;;
            *) command -v "$tool" ;;
        esac >/dev/null || missing+=("$tool")
    done
    ((${#missing[@]} == 0)) && exit
    echo "missing ${missing[*]}. On Debian and Ubuntu install gcc-mingw-w64-x86-64-posix" \
        "gcc-mingw-w64-i686-posix cmake ninja-build." >&2
    exit 1
fi

sysroot=$1
intact || python3 "$here/../prebuilt.py" fetch "wxe-vulkan-loader-$id" "$store" || true
if ! intact; then
    ANYOS_PREBUILT=0 bash "$0" --check  # it names missing tools
    mkdir -p "$2"
    link_posix_names "$2/names" {x86_64,i686}-w64-mingw32-gcc-posix
    work=$(cd "$2" && pwd)/$id
    bash "$here/build-vulkan-loader.sh" "$work"
    mkdir -p "$(dirname "$store")"
    # Publish the complete directory at once. Another build may do the same.
    part=$(mktemp -d "$store.XXXXXXXX")
    trap 'rm -rf "$part"' EXIT
    cp "${files[@]/#/$work/provider/}" "$part/"
    (cd "$part" && sha256sum "${files[@]}" >SHA256SUMS)
    [[ ! -e $store ]] || intact || rm -rf "$store"
    mv -T "$part" "$store" 2>/dev/null || intact
    python3 "$here/../prebuilt.py" offer "wxe-vulkan-loader-$id" "$store"
fi
share=$sysroot/System/share
install -D -m 644 "$store/vulkan-loader.txt" "$share/licenses/vulkan-loader/LICENSE"
python3 "$here/place_dll.py" "$store/vulkan-1.dll" "$share/wxe/vulkan_loader.dll"
install -D -m 644 "$store/vulkan-1_32.dll" "$share/wxe/vulkan_loader_32.dll"
# What the loader reads about each driver, see vulkan_registry.rs. The same files
# serve both kinds of programs, because each folder has its own drivers.
for name in wxe-vulkan wxe-vulkan-card; do
    printf '{"file_format_version": "1.0.0", "ICD": {"library_path": ".\\\\%s.dll", "api_version": "1.4.0"}}\n' \
        "$name" >"$share/wxe/$name.json"
done
echo "$id" >"$share/wxe/vulkan_loader.id"
