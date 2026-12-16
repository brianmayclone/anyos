#!/usr/bin/env bash
# Run from the repository root with CoreFS checked out beside anyOS.
set -euo pipefail
export RUSTUP_TOOLCHAIN="${RUSTUP_TOOLCHAIN:-nightly-2026-06-11}"
version=$(tr -d '[:space:]' < VERSION)
[[ $version =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]
if [[ ${GITHUB_REF_TYPE:-} == tag && ${GITHUB_REF_NAME:-} != "v$version" ]]; then
    echo "Tag does not match VERSION" >&2
    exit 1
fi
mkdir -p build/ci-tests dist
for file in tests/{compositor_pixels,anyui_controls,anyui_damage,graphics/render_alpha}.rs; do
    binary="build/ci-tests/$(basename "$file" .rs)"
    rustc --edition 2021 -Awarnings --test -O "$file" -o "$binary"
    "$binary"
done
cmake -S . -B build -G Ninja -DRUSTUP_EXECUTABLE=OFF -DANYOS_VERSION="$version"
cmake --build build --parallel "${ANYOS_JOBS:-4}" --target iso image bios-image
xorriso -indev build/anyos.iso -report_el_torito plain 2>&1 | tee build/ci-tests/boot.log
grep -q 'El Torito boot img' build/ci-tests/boot.log
cp build/anyos.iso dist/anyos-x86_64.iso
for image in anyos anyos-uefi; do
    zstd -q -f -T2 -3 "build/$image.img" -o "dist/$image.img.zst"
    zstd -t "dist/$image.img.zst"
done
(cd dist && sha256sum ./*.iso ./*.img.zst >SHA256SUMS && sha256sum -c SHA256SUMS)
