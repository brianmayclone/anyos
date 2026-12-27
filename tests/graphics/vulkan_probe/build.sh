#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Build everything for the Vulkan test that needs no graphics card of the host:
#   DIR/host        virglrenderer with Venus, computes for the virtual card
#   DIR/root        Linux root directory for the guest with /bin/vulkan_probe
#                   /bin/long_commands and /bin/many_threads
# Needs meson, ninja, glslangValidator and the development files of libdrm, gbm,
# EGL, epoxy, X11 and Vulkan. Then, with Xvfb and Mesa's lavapipe installed:
#   python3 tests/drivers/module_boot.py --vulkan DIR/host --root DIR/root \
#       --run '/bin/vulkan_probe 200' --memory 4096 --log DIR/guest.log
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
mesa_port=$here/../../../scripts/lxe-mesa
work=$(realpath -m "${1:-build/vulkan-probe}")
mkdir -p "$work" && cd "$work"
mesa=mesa-25.1.9.tar.xz
[[ -e $mesa ]] || { curl -fLSs "https://archive.mesa3d.org/$mesa" -o "$mesa.part" && mv "$mesa.part" "$mesa"; }
echo "412df33a1bb3c785ed698555a3972118a37c458e7accf6ae53f4bb87b3db454a  $mesa" | sha256sum -c -
[[ -d virglrenderer ]] || git clone -q --depth 1 --branch 1.2.0 https://gitlab.freedesktop.org/virgl/virglrenderer.git
rm -rf mesa host host-build guest-build shaders root
mkdir mesa shaders && tar -xf "$mesa" -C mesa --strip-components=1
git -C virglrenderer checkout -q -- .

# Since version 2.43 the C library has these two names itself.
own_names='#define once_flag mesa_once_flag\n#define call_once mesa_call_once'
sed -i "0,/^#include <pthread.h>/s//&\n$own_names/" virglrenderer/src/mesa/compat/c11/threads_posix.h
sed -i "0,/^typedef pthread_once_t  once_flag;/s//$own_names\n&/" mesa/src/c11/threads.h

meson setup host-build virglrenderer --buildtype=release -Dvenus=true -Dplatforms=egl,glx --prefix="$work/host" >host.log
ninja -C host-build -j "${JOBS:-6}" install >>host.log

patch --fuzz=0 -p1 -s -d mesa <"$mesa_port/venus.patch"
patch --fuzz=0 -p1 -s -d mesa <"$mesa_port/wake.patch"
patch --fuzz=0 -p1 -s -d mesa <"$mesa_port/lost.patch"
patch --fuzz=0 -p1 -s -d mesa <"$mesa_port/commands.patch"
patch --fuzz=0 -p1 -s -d mesa <"$mesa_port/rings.patch"
cp "$mesa_port/vn_renderer_lxe.c" mesa/src/virtio/vulkan/
for shader in square.comp triangle.vert triangle.frag; do
    glslangValidator -V --target-env vulkan1.0 --vn "${shader/./_}" -o "shaders/$shader.h" "$here/$shader" >/dev/null
done
cat >>mesa/src/virtio/vulkan/meson.build <<EOF
executable('vulkan_probe', files('$here/probe.c'),
  objects : libvulkan_virtio.extract_all_objects(recursive : true),
  include_directories : [inc_include, include_directories('../../../../shaders')],
  dependencies : [vn_deps], link_args : ['-static'])
executable('long_commands', files('$here/../long_commands.c'),
  objects : libvulkan_virtio.extract_all_objects(recursive : true),
  include_directories : [inc_include], dependencies : [vn_deps], link_args : ['-static'])
executable('many_threads', files('$here/../many_threads.c'),
  objects : libvulkan_virtio.extract_all_objects(recursive : true),
  include_directories : [inc_include, include_directories('../../../../shaders')],
  dependencies : [vn_deps], link_args : ['-static'])
EOF
off=(-D{glx,egl,gles1,gles2,llvm,zstd,zlib,expat,xmlconfig,shader-cache}=disabled)
# GCC 15 drops the contents of structures that Venus reads through their common head.
CFLAGS="${CFLAGS:-} -fno-strict-aliasing" meson setup guest-build mesa --buildtype=release -Dplatforms= -Dgallium-drivers= -Dvulkan-drivers=virtio \
    -Dbuild-tests=false --wrap-mode=nofallback "${off[@]}" >guest.log
ninja -C guest-build -j "${JOBS:-6}" src/virtio/vulkan/{vulkan_probe,long_commands,many_threads} >>guest.log
for program in vulkan_probe long_commands many_threads; do
    install -D -s "guest-build/src/virtio/vulkan/$program" "root/bin/$program"
done
echo "ready in $work"
