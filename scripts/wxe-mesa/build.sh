#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Optional external Win64 WGL provider. Never install a DLL into a guest here.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
work=${1:-build/wxe-mesa}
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
    mkdir unpack
    tar -xf "$archive" -C unpack
    patch --fuzz=0 -p1 -d "unpack/$source_dir" <"$here/virpipe.patch"
    mv "unpack/$source_dir" .
    rmdir unpack
fi
cp "$here/wxe_pipe.h" "$source_dir/src/gallium/winsys/virgl/vtest/"
# Applications can preload another Gallium implementation (e.g. Zink).
# Keep the WGL dispatch library linked to its own backend in that case.
setup=()
if [[ -f out/meson-private/coredata.dat ]]; then
    setup+=(--reconfigure)
fi
meson setup "${setup[@]}" out "$source_dir" --buildtype=release --cross-file="$here/mingw64.ini" \
    -Dgallium-drivers=virgl,softpipe -Dgallium-wgl-dll-name=wxe_gallium_wgl \
    -Dplatforms=windows -Dglx=disabled \
    -Dvulkan-drivers= -Dllvm=disabled -Degl=disabled -Dgles1=disabled -Dgles2=disabled \
    -Dzlib=disabled -Dzstd=disabled -Dshared-glapi=disabled -Dbuild-tests=false --wrap-mode=nofallback
ninja -C out -j "${JOBS:-8}" src/gallium/targets/libgl-gdi/opengl32.dll
mkdir -p provider
cp out/src/gallium/targets/{libgl-gdi/opengl32.dll,wgl/wxe_gallium_wgl.dll} provider/
