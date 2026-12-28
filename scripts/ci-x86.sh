#!/usr/bin/env bash
# Run from the repository root.
set -euo pipefail
. scripts/toolchain_env.sh
version=$(python3 scripts/version.py)
[[ $version =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]
if [[ ${GITHUB_REF_TYPE:-} == tag && ${GITHUB_REF_NAME:-} != "v$version" ]]; then
    echo "Tag does not match VERSION" >&2
    exit 1
fi
mkdir -p build/ci-tests dist
bash scripts/ci-tests.sh
# Keep public media minimal until the matching source bundle is published.
# The Android system files stay out until their licenses are settled.
cmake -S . -B build -G Ninja -DANYOS_ISO_LXE_BASE=OFF -DANYOS_AXE_RUNTIME=OFF -DANYOS_VERSION="$version" -DANYOS_USERS_CONF="$PWD/config/release-users.conf"
cmake --build build --parallel "${ANYOS_JOBS:-4}" --target iso image bios-image
# A missing tool only makes CMake leave a part out. Releases need them all.
python3 scripts/pack_update.py --check build/sysroot
# A folder that was built before can hold programs older than their sources.
python3 scripts/check_built.py build
python3 tests/compat/ntfs_resize_bridge.py build/sysroot/System/libexec/ntfsresize-bridge
font_header=$(find build/user-target -path '*/libwxecore*/out/font.h' -print -quit)
test -s "$font_header"
# The host probe includes Win32 sources with 16-bit wide string literals.
cc -fshort-wchar -fwrapv -O2 -Wall -Wextra -I"$(dirname "$font_header")" tests/compat/windows_gdi.c libs/libwxecore/win32/dib_mirror.c -o build/ci-tests/windows_gdi
build/ci-tests/windows_gdi
xorriso -indev build/anyos.iso -report_el_torito plain 2>&1 | tee build/ci-tests/boot.log
for firmware in BIOS UEFI; do
    grep -Eq "El Torito boot img .* $firmware +y +none" build/ci-tests/boot.log
done
python3 tests/compat/check_installer_iso.py build/anyos.iso
python3 tests/compat/check_live_iso.py build/anyos.iso
python3 tests/compat/check_upgrade_iso.py build/anyos.iso
# Check the actual release medium even when the working sysroot has extra users.
accounts=$(mktemp -d)
trap 'chmod -R u+w "$accounts" && rm -rf "$accounts"' EXIT
xorriso -osirrox on -indev build/anyos.iso -extract /SYSTEM/USERS "$accounts/db" -extract /USERS "$accounts/homes"
cmp "$accounts/db/PASSWD" build/iso-accounts/System/users/passwd
cmp "$accounts/db/GROUP" build/iso-accounts/System/users/group
test "$(cut -d: -f1 "$accounts/db/PASSWD")" = root
test -z "$(find "$accounts/homes" -mindepth 1 -print -quit)"
rm -f build/ci-tests/krnl64
xorriso -osirrox on -indev build/anyos.iso -extract /SYSTEM/KRNL64 build/ci-tests/krnl64
bash scripts/export-store.sh dist/store "$version"
tar -czf "dist/store-v$version.tar.gz" -C dist/store "v$version"
python3 scripts/pack_update.py build/sysroot build/ci-tests/krnl64 dist "$version"
cp build/anyos.iso dist/anyos-x86_64.iso
for image in anyos anyos-uefi; do
    zstd -q -f -T2 -3 "build/$image.img" -o "dist/$image.img.zst"
    zstd -t "dist/$image.img.zst"
done
(cd dist && sha256sum ./*.iso ./*.img.zst ./*.manifest ./*.payload ./*.tar.gz >SHA256SUMS && sha256sum -c SHA256SUMS)
