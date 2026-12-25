#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Optional external Linux x86-64 Venus provider. Does not install into a guest.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
work=${1:-build/lxe-venus}
mkdir -p "$work"
cd "$work"
source_dir=mesa-25.0.7
archive=$source_dir.tar.xz
if [[ ! -e $archive ]]; then
    curl -fLSs "https://archive.mesa3d.org/$archive" -o "$archive.part"
    mv "$archive.part" "$archive"
fi
echo "592272df3cf01e85e7db300c449df5061092574d099da275d19e97ef0510f8a6  $archive" | sha256sum -c -
tmp=$(mktemp -d ./unpack.XXXXXXXX)
trap 'rm -rf "$tmp"' EXIT
tar -xf "$archive" -C "$tmp"
patch --fuzz=0 -p1 -d "$tmp/$source_dir" <"$here/venus.patch"
patch --fuzz=0 -p1 -d "$tmp/$source_dir" <"$here/wake.patch"
patch --fuzz=0 -p1 -d "$tmp/$source_dir" <"$here/lost.patch"
cp "$here/vn_renderer_lxe.c" "$tmp/$source_dir/src/virtio/vulkan/"
(
    cd "$tmp"
    meson setup out mesa-25.0.7 --buildtype=release -Dgallium-drivers= -Dplatforms=x11 -Dglx=disabled -Dvulkan-drivers=virtio -Dllvm=disabled -Degl=disabled -Dgles1=disabled -Dgles2=disabled -Dshared-glapi=disabled -Dbuild-tests=false --wrap-mode=nofallback
    ninja -C out -j "${JOBS:-6}" src/virtio/vulkan/libvulkan_virtio.so
)
install -m 755 "$tmp/out/src/virtio/vulkan/libvulkan_virtio.so" libvulkan_lxe.so
printf '%s\n' '{"file_format_version":"1.0.0","ICD":{"library_path":"./libvulkan_lxe.so","api_version":"1.3.0"}}' > lxe.json
