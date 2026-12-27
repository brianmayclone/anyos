#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Optional external Direct3D 9 provider for PE32 programs. It runs Gallium
# Nine on the isolated VirGL context. Does not install into a guest.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
work=${1:-build/wxe-nine32}
mkdir -p "$work"
cd "$work"
source_dir=mesa-25.0.7
archive=$source_dir.tar.xz
if [[ ! -e $archive ]]; then
    curl -fLSs "https://archive.mesa3d.org/$archive" -o "$archive.part"
    mv "$archive.part" "$archive"
fi
echo "592272df3cf01e85e7db300c449df5061092574d099da275d19e97ef0510f8a6  $archive" | sha256sum -c -
if [[ ! -d $source_dir ]]; then
    tmp=$(mktemp -d ./unpack.XXXXXXXX)
    trap 'rm -rf "$tmp"' EXIT
    tar -xf "$archive" -C "$tmp"
    for change in virpipe nine; do
        patch --fuzz=0 -p1 -d "$tmp/$source_dir" <"$here/$change.patch"
    done
    sha256sum "$here"/{virpipe,nine}.patch >"$tmp/$source_dir/.wxe-patch"
    mv "$tmp/$source_dir" .
fi
sha256sum --check "$source_dir/.wxe-patch" || {
    echo 'Start in a fresh build directory after changing a patch.' >&2
    exit 1
}
cp "$here"/{wxe_d3d9,wxe_surface_dc}.c "$source_dir/src/gallium/targets/wxe-d3d9/"
cp "$here"/{wxe_present,wxe_surface_dc}.h "$source_dir/src/gallium/frontends/nine/"
cp "$here/wxe_pipe.h" "$source_dir/src/gallium/winsys/virgl/vtest/"
if [[ ! -f out/build.ninja ]]; then
    meson setup out "$source_dir" --buildtype=release --cross-file="$here/mingw32.ini" \
        -Dgallium-drivers=virgl,softpipe -Dplatforms=windows -Dglx=disabled \
        -Dvulkan-drivers= -Dllvm=disabled -Degl=disabled -Dgles1=disabled -Dgles2=disabled -Dopengl=true \
        -Dzlib=disabled -Dzstd=disabled -Dshared-glapi=disabled -Dbuild-tests=false --wrap-mode=nofallback
fi
ninja -C out -j "${JOBS:-6}" src/gallium/targets/wxe-d3d9/d3d9.dll
mkdir -p provider
i686-w64-mingw32-strip -o provider/d3d9.dll out/src/gallium/targets/wxe-d3d9/d3d9.dll
