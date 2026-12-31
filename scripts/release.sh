#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Build everything that a release offers, in an empty folder and under a neutral path.
#
#   scripts/release.sh FOLDER [COMMIT]
#
# FOLDER must be new or empty. It gets the installer, the update and its
# manifest in FOLDER/dist. Signing is a separate step: scripts/sign-update.sh.
#
# The build sees the system read-only, no home folder at all, and the sources as
# /build/anyos. So neither an account nor a private path ends up in a program.
# Sources and finished parts are kept in a cache of its own.
#
#   ANYOS_JOBS=8                 compilers at the same time
#   ANYOS_RELEASE_CACHE=PATH     default ~/.cache/anyos-release
#   ANYOS_RELEASE_TOOLS=FILE     a shell file that is read first, for build tools
#                                outside of /usr
#   ANYOS_RELEASE_TOOLS_DIR=PATH the folder these tools are in
#   ANYOS_RELEASE_MODULES=FOLDER further drivers from scripts/build_drm_module.py,
#                                each NAME.mod with its NAME.licences.txt
set -euo pipefail
root=$(cd "$(dirname "$0")/.." && pwd)

if [[ ${1:-} == --inside ]]; then
    cd /build/anyos
    [[ ! -f /build/tools.sh ]] || . /build/tools.sh
    . scripts/toolchain_env.sh
    version=$(python3 scripts/version.py)
    [[ $version =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]
    echo "Version $version from $(git rev-parse --short=12 HEAD)"
    modules=()
    for module in /build/modules/*.mod; do
        [[ ! -e $module ]] || modules+=("$module")
    done
    cmake -S . -B build -G Ninja -DANYOS_VERSION="$version" -DANYOS_USERS_CONF="$PWD/config/release-users.conf" \
        -DANYOS_ISO_LXE_BASE=OFF -DANYOS_AXE_RUNTIME=ON -DANYOS_KUNIT=OFF -DANYOS_DRIVER_MODULES="$(IFS=";"; echo "${modules[*]}")" \
        -DANYOS_DRIVER_ASSISTANCE=ON -DANYOS_VISIT_DRIVERS=OFF -DANYOS_IMAGE_SIZE_MIB=4096
    cmake --build build --parallel "${ANYOS_JOBS:-8}" --target iso
    python3 scripts/check_built.py build
    scripts/no_test_parts.sh build
    # A missing tool only makes CMake leave a part out. Releases need them all.
    python3 scripts/pack_update.py --check build/sysroot
    for part in share/wxe/{d3d9,d3d11,d3d12,opengl32,wxe_gallium_wgl}.dll share/licenses/mesa/opengl.rst \
        share/licenses/{vkd3d-proton/LICENSE,dxil-spirv/LICENSE.MIT,dxbc-spirv/LICENSE} mxe/bin/mxe-host \
        share/lxe/vulkan/libvulkan_anyos.so libexec/ntfsresize-bridge share/axe/android.list \
        Drivers/modules/amdgpu.mod Drivers/modules/amdgpu.licences.txt Drivers/firmware/amdgpu/LICENSE.amdgpu; do
        [[ -s build/sysroot/System/$part ]] || { echo "Missing in the system: $part" >&2; exit 1; }
    done
    for module in "${modules[@]}"; do
        cmp "$module" "build/sysroot/System/Drivers/modules/${module##*/}"
        cmp "${module%.mod}.licences.txt" "build/sysroot/System/Drivers/modules/$(basename "$module" .mod).licences.txt"
        [[ ${module##*/} != i915.mod || -s build/sysroot/System/Drivers/firmware/i915/LICENSE.i915 ]] ||
            { echo "Missing in the system: firmware for i915" >&2; exit 1; }
    done
    python3 tests/compat/ntfs_resize_bridge.py build/sysroot/System/libexec/ntfsresize-bridge
    mkdir -p build/ci-tests dist
    xorriso -indev build/anyos.iso -report_el_torito plain >build/ci-tests/boot.log 2>&1
    for firmware in BIOS UEFI; do
        grep -Eq "El Torito boot img .* $firmware +y +none" build/ci-tests/boot.log
    done
    python3 tests/compat/check_installer_iso.py build/anyos.iso
    python3 tests/compat/check_live_iso.py build/anyos.iso
    python3 tests/compat/check_upgrade_iso.py build/anyos.iso
    # The medium has one account, whatever the system root was used for.
    accounts=$(mktemp -d)
    trap 'chmod -R u+w "$accounts" && rm -rf "$accounts"' EXIT
    xorriso -osirrox on -indev build/anyos.iso -extract /SYSTEM/USERS "$accounts/db" -extract /USERS "$accounts/homes" \
        -extract /SYSTEM/KRNL64 "$accounts/krnl64" -extract /INSTALL/UPDATE.MANIFEST "$accounts/iso.manifest" 2>/dev/null
    cmp "$accounts/db/PASSWD" build/iso-accounts/System/users/passwd
    cmp "$accounts/db/GROUP" build/iso-accounts/System/users/group
    [[ $(cut -d: -f1 "$accounts/db/PASSWD") == root ]]
    [[ -z $(find "$accounts/homes" -mindepth 1 -print -quit) ]]
    python3 scripts/pack_update.py build/sysroot "$accounts/krnl64" dist "$version"
    # An installation from the medium has every file of the update.
    missing=$(comm -13 <(tail -n +2 "$accounts/iso.manifest" | cut -f3 | sort) \
        <(tail -n +2 dist/anyos-x86_64.manifest | cut -f3 | sort))
    [[ -z $missing ]] || { echo "Not on the medium:" "$missing" >&2; exit 1; }
    bash scripts/export-store.sh dist/store "$version"
    tar --owner=0 --group=0 --numeric-owner -czf "dist/store-v$version.tar.gz" -C dist/store "v$version"
    rm -rf dist/store
    cp --reflink=auto build/anyos.iso dist/anyos-x86_64.iso
    # The largest file that GitHub accepts
    [[ $(stat -c %s dist/anyos-x86_64.iso) -lt 2147483648 ]]
    exit
fi

[[ $# -ge 1 && $# -le 2 && $1 != -* ]] || { sed -n '3,23s/^# \{0,1\}//p' "$0" >&2; exit 1; }
command -v bwrap >/dev/null || { echo "bwrap is missing (package bubblewrap)" >&2; exit 1; }
mkdir -p "$1"
out=$(cd "$1" && pwd)
[[ -z $(ls -A "$out") ]] || { echo "$out is not empty" >&2; exit 1; }
cache=${ANYOS_RELEASE_CACHE:-${XDG_CACHE_HOME:-$HOME/.cache}/anyos-release}
mkdir -p "$cache"/{cache,registry} "$out"/{home,tmp}
rustup=${RUSTUP_HOME:-$HOME/.rustup}

# Only what is committed. The copy does not refer to the original.
git clone -q --no-hardlinks --no-checkout "$root" "$out/anyos"
git -C "$out/anyos" checkout -q --detach "$(git -C "$root" rev-parse "${2:-HEAD}^{commit}")"
git -C "$out/anyos" remote remove origin

box=(--unshare-pid --unshare-uts --unshare-ipc --hostname build --die-with-parent --clearenv
    --ro-bind /usr /usr --ro-bind /etc /etc --proc /proc --dev /dev
    --bind "$out/tmp" /tmp --dir /build --bind "$out/home" /build/home --bind "$out/anyos" /build/anyos
    --bind "$cache/cache" /build/home/.cache --bind "$cache/registry" /build/home/.cargo/registry
    --ro-bind "$rustup" /build/home/.rustup
    --setenv HOME /build/home --setenv USER build --setenv LOGNAME build --setenv LANG C.UTF-8
    --setenv PATH /usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin --setenv ANYOS_JOBS "${ANYOS_JOBS:-8}"
    --ro-bind-try /run/systemd/resolve /run/systemd/resolve --chdir /build/anyos
    # Some steps unpack missing tools from the packages of the distribution.
    --ro-bind-try /var/lib/apt /var/lib/apt --ro-bind-try /var/lib/dpkg /var/lib/dpkg)
for link in bin sbin lib lib64; do
    if [[ -L /$link ]]; then box+=(--symlink "$(readlink "/$link")" "/$link"); else box+=(--ro-bind-try "/$link" "/$link"); fi
done
if [[ -n ${ANYOS_RELEASE_TOOLS:-} ]]; then
    box+=(--ro-bind "$(realpath "$ANYOS_RELEASE_TOOLS")" /build/tools.sh)
    [[ -z ${ANYOS_RELEASE_TOOLS_DIR:-} ]] || box+=(--ro-bind "$ANYOS_RELEASE_TOOLS_DIR" "$ANYOS_RELEASE_TOOLS_DIR")
fi
if [[ -n ${ANYOS_RELEASE_MODULES:-} ]]; then
    ls "$ANYOS_RELEASE_MODULES"/*.mod
    box+=(--ro-bind "$(realpath "$ANYOS_RELEASE_MODULES")" /build/modules)
fi
bwrap "${box[@]}" bash scripts/release.sh --inside

mv "$out/anyos/dist" "$out/dist"
python3 "$out/anyos/scripts/check_private.py" "$out/dist" "$out/anyos/build/sysroot"
(cd "$out/dist" && sha256sum anyos-x86_64.iso anyos-x86_64.manifest anyos-x86_64.payload store-v*.tar.gz >SHA256SUMS)
echo "Ready to sign: $out/dist"
