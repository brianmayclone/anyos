#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Optional external Windows WGL provider. Never install a DLL into a guest here.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
case ${WXE_WGL_DRIVER:-virgl} in
    combined) drivers=virgl,softpipe,zink; backend=wxe_gallium_wgl; default=build/wxe-wgl ;;
    virgl) drivers=virgl,softpipe; backend=wxe_gallium_wgl; default=build/wxe-mesa ;;
    zink)  drivers=zink; backend=wxe_zink_wgl; default=build/wxe-zink ;;
    *) echo "WXE_WGL_DRIVER must be combined, virgl or zink" >&2; exit 1 ;;
esac
case ${WXE_WGL_BITS:-64} in
    64) cross=mingw64.ini ;;
    32) cross=mingw32.ini; default=$default-32 ;;
    *) echo "WXE_WGL_BITS must be 32 or 64" >&2; exit 1 ;;
esac
work=${1:-$default}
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
    if [[ $drivers != zink ]]; then
        patch --fuzz=0 -p1 -d "unpack/$source_dir" <"$here/virpipe.patch"
    fi
    if [[ $drivers == *zink ]]; then
        patch --fuzz=0 -p1 -d "unpack/$source_dir" <"$here/zink.patch"
    fi
    if [[ $drivers == *,zink ]]; then
        patch --fuzz=0 -p1 -d "unpack/$source_dir" <"$here/wgl-select.patch"
    fi
    echo "$drivers" > "unpack/$source_dir/.wxe-drivers"
    mv "unpack/$source_dir" .
    rmdir unpack
fi
if [[ ! -f $source_dir/.wxe-drivers || $(<"$source_dir/.wxe-drivers") != "$drivers" ]]; then
    echo "Use a fresh work directory for the $drivers build." >&2
    exit 1
fi
if [[ $drivers != zink ]]; then
    grep -q wxe_pipe.h "$source_dir/src/gallium/winsys/virgl/vtest/virgl_vtest_socket.c" || {
        echo 'Use a separate work directory for the VirGL provider.' >&2
        exit 1
    }
    cp "$here/wxe_pipe.h" "$source_dir/src/gallium/winsys/virgl/vtest/"
elif ! grep -q 'cdt->type != KOPPER_WIN32' "$source_dir/src/gallium/drivers/zink/zink_kopper.c"; then
    echo 'Use a separate work directory for the Zink provider.' >&2
    exit 1
fi
# Applications can preload another Gallium implementation (e.g. Zink).
# Keep the WGL dispatch library linked to its own backend in that case.
setup=()
if [[ -f out/meson-private/coredata.dat ]]; then
    setup+=(--reconfigure)
fi
meson setup "${setup[@]}" out "$source_dir" --buildtype=release --cross-file="$here/$cross" \
    -Dgallium-drivers="$drivers" -Dgallium-wgl-dll-name="$backend" \
    -Dplatforms=windows -Dglx=disabled \
    -Dvulkan-drivers= -Dllvm=disabled -Degl=disabled -Dgles1=disabled -Dgles2=disabled \
    -Dzlib=disabled -Dzstd=disabled -Dshared-glapi=disabled -Dbuild-tests=false --wrap-mode=nofallback
ninja -C out -j "${JOBS:-8}" src/gallium/targets/libgl-gdi/opengl32.dll
mkdir -p provider
cp out/src/gallium/targets/{libgl-gdi/opengl32.dll,wgl/"$backend".dll} provider/
