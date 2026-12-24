#!/usr/bin/env bash
# Copyright (c) 2024-2026 Christian Moeller
#
# This project is open source and community-driven.
# Contributions are welcome! See README.md for details.
#
# SPDX-License-Identifier: MIT

# Check what this computer needs to build anyOS, and install it on request.
# Without --install nothing is changed. Safe to run repeatedly.
set -euo pipefail

usage() {
    cat <<'EOF'
Usage: scripts/setup_toolchain.sh [--install] [--basic] [--tests] [--yes]

  (no option)  Only check, and name everything that is missing
  --install    Install what is missing. Shows the commands and asks first
  --basic      Only what "build.sh --basic" needs, without Direct3D for Windows
               programs, the macOS runtime, sound and Vulkan for Linux programs
  --tests      Also cover the tools of the release checks (scripts/ci-x86.sh)
  --yes        Do not ask before installing
EOF
}

INSTALL=0 FULL=1 TESTS=0 YES=0
for arg in "$@"; do
    case "$arg" in
        --install) INSTALL=1 ;;
        --basic) FULL=0 ;;
        --full) FULL=1 ;; # the default
        --tests) TESTS=1 ;;
        --yes|-y) YES=1 ;;
        --help|-h) usage; exit 0 ;;
        *) usage >&2; exit 2 ;;
    esac
done

PROJECT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
COREFS_DIR="$(dirname "$PROJECT_DIR")/corefs"
RUST_NIGHTLY="${RUSTUP_TOOLCHAIN:-$(sed -n 's/^channel = "\(.*\)"$/\1/p' "$PROJECT_DIR/rust-toolchain.toml")}"
COREFS_COMMIT=75e0d8a6355ce751f49c2eba1ba9c371a3b7f627
MUSL=x86_64-unknown-linux-musl
PATH="$PATH:$HOME/.cargo/bin:/usr/sbin:/sbin"

case "$(uname -s)" in
    Darwin) COLUMN=6; MANAGER=(brew install) ;;
    Linux)
        if command -v apt-get >/dev/null; then COLUMN=3; MANAGER=(sudo apt-get install -y)
        elif command -v dnf >/dev/null; then COLUMN=4; MANAGER=(sudo dnf install -y)
        elif command -v pacman >/dev/null; then COLUMN=5; MANAGER=(sudo pacman -S --needed --noconfirm)
        else COLUMN=3; MANAGER=()
        fi ;;
    *) echo "Unsupported system. Use Linux, macOS, or WSL2 on Windows." >&2; exit 1 ;;
esac
if [ "$(id -u)" = 0 ] && [ "${MANAGER[0]:-}" = sudo ]; then MANAGER=("${MANAGER[@]:1}"); fi

# group | check | apt | dnf | pacman | brew
# A check is a program, py:MODULE, inc:HEADER, m4:MACROS, lib:FILE, ovmf or llvm:PROGRAM
# (from LLVM 19 or newer, for the C++ library of the macOS runtime). "-" means: not needed
# or not available there.
TABLE='
base|git|git|git|git|git
base|curl|curl|curl|curl|curl
base|cc|build-essential|gcc|base-devel|-
base|c++|build-essential|gcc-c++|base-devel|-
base|make|make|make|make|-
base|patch|patch|patch|patch|-
base|cmake|cmake|cmake|cmake|cmake
base|ninja|ninja-build|ninja-build|ninja|ninja
base|nasm|nasm|nasm|nasm|nasm
base|clang|clang|clang|clang|llvm
base|ld.lld|lld|lld|lld|lld
base|llvm-ar|llvm|llvm|llvm|llvm
base|llvm-dlltool|llvm|llvm|llvm|llvm
base|python3|python3|python3|python|python3
base|py:ensurepip|python3-venv|python3-pip|python|python3
base|py:PIL|python3-pil|python3-pillow|python-pillow|pillow
base|autoconf|autoconf|autoconf|autoconf|-
base|automake|automake|automake|automake|-
base|libtoolize|libtool|libtool|libtool|-
base|m4:libgcrypt|libgcrypt20-dev|libgcrypt-devel|libgcrypt|-
base|lib:libc.a|libc6-dev|glibc-static|glibc|-
base|pkg-config|pkg-config|pkgconf-pkg-config|pkgconf|pkgconf
base|debugfs|e2fsprogs|e2fsprogs|e2fsprogs|-
base|qemu-system-x86_64|qemu-system-x86|qemu-system-x86|qemu-desktop|qemu
base|ovmf|ovmf|edk2-ovmf|edk2-ovmf|qemu
full|llvm:clang|clang-20|clang|clang|-
full|llvm:ld64.lld|lld-20|lld|lld|-
full|llvm:llvm-nm|llvm-20|llvm|llvm|-
full|i686-w64-mingw32-g++|g++-mingw-w64-i686-posix|mingw32-gcc-c++|mingw-w64-gcc|-
full|x86_64-w64-mingw32-g++|g++-mingw-w64-x86-64-posix|mingw64-gcc-c++|mingw-w64-gcc|-
full|meson|meson|meson|meson|-
full|bison|bison|bison|bison|-
full|flex|flex|flex|flex|-
full|glslangValidator|glslang-tools|glslang|glslang|-
full|py:mako|python3-mako|python3-mako|python-mako|-
full|py:yaml|python3-yaml|python3-pyyaml|python-yaml|-
full|py:packaging|python3-packaging|python3-packaging|python-packaging|-
full|inc:alsa/pcm_external.h|libasound2-dev|alsa-lib-devel|alsa-lib|-
full|inc:vulkan/vk_icd.h|libvulkan-dev|vulkan-headers|vulkan-headers|-
full|inc:xcb/xcb.h|libxcb1-dev|libxcb-devel|libxcb|-
tests|iasl|acpica-tools|acpica-tools|acpica|acpica
tests|xorriso|xorriso|xorriso|libisoburn|xorriso
tests|zstd|zstd|zstd|zstd|zstd
tests|mkfs.exfat|exfatprogs|exfatprogs|exfatprogs|-
tests|mkntfs|ntfs-3g|ntfsprogs|ntfs-3g|-
'

present() {
    case "$1" in
        py:*) python3 -c "import ${1#py:}" 2>/dev/null ;;
        inc:*) [ -f "/usr/include/${1#inc:}" ] ;;
        m4:*) [ -f "/usr/share/aclocal/${1#m4:}.m4" ] ;;
        lib:*)
            local dir
            for dir in /usr/lib64 /usr/lib/x86_64-linux-gnu /usr/lib; do
                [ -f "$dir/${1#lib:}" ] && return
            done
            return 1 ;;
        llvm:*)
            local dir major
            major=$(clang -dumpversion 2>/dev/null | cut -d. -f1)
            if [ "${major:-0}" -ge 19 ] && command -v "${1#llvm:}" >/dev/null; then return; fi
            # Debian and Ubuntu keep other versions here. toolchain_env.sh uses them.
            for dir in /usr/lib/llvm-{30..19}/bin; do
                [ -x "$dir/${1#llvm:}" ] && return
            done
            return 1 ;;
        ovmf)
            local file
            for file in /usr/share/{OVMF,ovmf,qemu,edk2/ovmf,edk2/x64,edk2-ovmf}/{OVMF_CODE,OVMF_CODE_4M,OVMF_CODE.4m,OVMF}.fd \
                {/opt/homebrew,/usr/local}/share/qemu/edk2-x86_64-code.fd; do
                [ -f "$file" ] && return
            done
            return 1 ;;
        *) command -v "$1" >/dev/null ;;
    esac
}

PACKAGES=() OPTIONAL=() PROBLEMS=0
scan() {
    local row group check package
    PACKAGES=() OPTIONAL=() PROBLEMS=0
    while IFS= read -r row; do
        [ -n "$row" ] || continue
        IFS='|' read -r group check _ <<<"$row"
        package=$(cut -d'|' -f"$COLUMN" <<<"$row")
        if [ "$package" = - ] || present "$check"; then continue; fi
        if [ "$group" = tests ] && [ "$TESTS" = 0 ]; then continue; fi
        if [ "$group" != full ] || [ "$FULL" = 1 ]; then
            echo "  missing: $check (package $package)"
            case " ${PACKAGES[*]:-} " in *" $package "*) ;; *) PACKAGES+=("$package") ;; esac
            PROBLEMS=1
        else
            OPTIONAL+=("$check")
        fi
    done <<<"$TABLE"
}

confirm() {
    echo "  > $*"
    [ "$YES" = 1 ] && return
    local answer=
    read -r -p "  Run this? [y/N] " answer || true
    [[ $answer == [yYjJ]* ]]
}

rust_ready() {
    local parts
    parts=$(rustup component list --toolchain "$RUST_NIGHTLY" --installed 2>/dev/null) || return 1
    [[ $parts == *rust-src* && $parts == *llvm-tools* ]]
}
musl_ready() {
    local targets
    targets=$(rustup target list --toolchain stable --installed 2>/dev/null) || return 1
    [[ $targets == *"$MUSL"* ]]
}
corefs_ready() {
    [ "$(git -C "$COREFS_DIR" rev-parse HEAD 2>/dev/null)" = "$COREFS_COMMIT" ]
}

echo "Packages"
scan
if [ "$PROBLEMS" = 0 ]; then
    echo "  complete"
elif [ "$INSTALL" = 1 ]; then
    if [ ${#MANAGER[@]} = 0 ]; then
        echo "  No supported package manager (apt, dnf, pacman, brew). Install them yourself." >&2
    elif confirm "${MANAGER[@]}" "${PACKAGES[@]}"; then
        if [[ " ${MANAGER[*]} " == *" apt-get "* ]]; then
            "${MANAGER[@]:0:${#MANAGER[@]}-2}" update -q
        fi
        "${MANAGER[@]}" "${PACKAGES[@]}"
        scan
    fi
fi
FAILED=$PROBLEMS
if [ ${#OPTIONAL[@]} -gt 0 ]; then
    echo "  not covered with --basic: ${OPTIONAL[*]}"
fi

echo "Rust"
if ! command -v rustup >/dev/null; then
    echo "  missing: rustup"
    if [ "$INSTALL" = 1 ] && confirm "download https://sh.rustup.rs and run it for your account"; then
        installer=$(mktemp)
        curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs -o "$installer"
        sh "$installer" -y --profile minimal --default-toolchain none
        rm -f "$installer"
    fi
fi
if ! rust_ready; then
    echo "  missing: $RUST_NIGHTLY with rust-src and llvm-tools-preview"
    if [ "$INSTALL" = 1 ] && command -v rustup >/dev/null; then
        rustup toolchain install "$RUST_NIGHTLY" --profile minimal --component rust-src --component llvm-tools-preview
    fi
fi
if rust_ready; then echo "  $RUST_NIGHTLY complete"; else FAILED=1; fi
if [ "$FULL" = 1 ] && [ "$(uname -s)" = Linux ]; then
    if ! musl_ready && [ "$INSTALL" = 1 ] && command -v rustup >/dev/null; then
        rustup toolchain install stable --profile minimal --target "$MUSL"
    fi
    if musl_ready; then echo "  stable with $MUSL complete"
    else echo "  missing: stable with target $MUSL"; FAILED=1; fi
fi

echo "CoreFS"
if [ ! -e "$COREFS_DIR" ] && [ "$INSTALL" = 1 ]; then
    git clone -q https://github.com/corevm-team/corefs.git "$COREFS_DIR"
    git -C "$COREFS_DIR" checkout -q --detach "$COREFS_COMMIT"
fi
if corefs_ready; then
    echo "  complete: $COREFS_DIR"
elif [ -e "$COREFS_DIR" ]; then
    # Never change a checkout that may contain somebody's work.
    echo "  warning: $COREFS_DIR is not at the tested commit $COREFS_COMMIT"
else
    echo "  missing: $COREFS_DIR"
    FAILED=1
fi

echo
if [ "$FAILED" = 0 ]; then
    if [ "$FULL" = 1 ]; then echo "Ready. Next: scripts/build.sh, then scripts/run.sh --kvm"
    else echo "Ready. Next: scripts/build.sh --basic, then scripts/run.sh --kvm"; fi
else
    if [ "$INSTALL" = 0 ]; then echo "Something is missing. Repeat this command with --install"
    else echo "Something is still missing, see above."; fi
    exit 1
fi
