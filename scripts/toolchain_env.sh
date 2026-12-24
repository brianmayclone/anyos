# SPDX-License-Identifier: MIT
# Source this file: tools and versions shared by build.sh and ci-x86.sh.
_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

# A shell opened before rustup was installed does not have it in PATH yet.
PATH="$PATH:$HOME/.cargo/bin"

# rust-toolchain.toml holds the only version number. An environment variable
# also reaches cargo outside the checkout (e.g. scripts/build_axe.py).
if [ -z "${RUSTUP_TOOLCHAIN:-}" ]; then
    RUSTUP_TOOLCHAIN="$(sed -n 's/^channel = "\(.*\)"$/\1/p' "$_root/rust-toolchain.toml")"
fi
export RUSTUP_TOOLCHAIN
if ! rustup run "$RUSTUP_TOOLCHAIN" rustc --version >/dev/null 2>&1; then
    echo "Rust toolchain $RUSTUP_TOOLCHAIN is missing. Run: scripts/setup_toolchain.sh --install" >&2
    exit 1
fi
if [ ! -f "$_root/../corefs/corefs-core/Cargo.toml" ]; then
    echo "CoreFS is missing beside the anyOS checkout. Run: scripts/setup_toolchain.sh --install" >&2
    exit 1
fi

# libwxecore links PE32 helpers with lld-link. Distribution LLD releases can be
# too old, so use the toolchain's rust-lld (it picks the COFF flavor from the
# name lld-link).
if [ -z "${LLD_LINK:-}" ]; then
    _lld="$(rustup run "$RUSTUP_TOOLCHAIN" rustc --print target-libdir)/../bin/rust-lld"
    _dir="${XDG_CACHE_HOME:-$HOME/.cache}/anyos/lld-$RUSTUP_TOOLCHAIN"
    if [ -x "$_lld" ]; then
        mkdir -p "$_dir"
        ln -sf "$_lld" "$_dir/lld-link"
        export LLD_LINK="$_dir/lld-link"
    fi
fi

# The C++ library of the macOS runtime needs Clang 19. Ubuntu 24.04 has 18 as
# the default and newer versions beside it.
_version="$(clang -dumpversion 2>/dev/null | cut -d. -f1)"
if [ "${_version:-0}" -lt 19 ]; then
    for _dir in /usr/lib/llvm-{30..19}/bin; do
        if [ -x "$_dir/clang" ] && [ -x "$_dir/ld64.lld" ] && [ -x "$_dir/llvm-nm" ]; then
            PATH="$_dir:$PATH"
            break
        fi
    done
fi

# Debian and Ubuntu install LLVM tools with a version suffix.
if [ -z "${LLVM_RC:-}" ] && ! command -v llvm-rc >/dev/null 2>&1; then
    for _version in {30..14}; do
        if command -v "llvm-rc-$_version" >/dev/null 2>&1; then
            LLVM_RC="$(command -v "llvm-rc-$_version")"
            export LLVM_RC
            break
        fi
    done
fi
unset _root _lld _dir _version
