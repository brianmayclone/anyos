#!/usr/bin/env bash
# Stage the Rust bootloader and the unmodified ELF on a FAT directory tree.
set -euo pipefail
if [[ $# != 2 || $1 -ef $2 || -d $2 ]]; then
    echo "Usage: $0 kernel.elf ESP/EFI/BOOT/BOOTAA64.EFI" >&2
    exit 2
fi
repo=$(cd "$(dirname "$0")/../.." && pwd)
kernel=$(realpath -e "$1")
# A standalone BOOTAA64.EFI output keeps System/ beside it for staging.
dest=$(dirname "$2")
esp=${dest%/EFI/BOOT}
if [[ $dest == EFI/BOOT ]]; then esp=.; fi
target=${UEFI_TARGET_DIR:-"$repo/build/arm64/uefi-target"}
mkdir -p "$dest" "$esp/System" "$target"
target=$(realpath "$target")
if ! command -v cargo >/dev/null && [[ -f $HOME/.cargo/env ]]; then
    source "$HOME/.cargo/env"
fi
(
    cd "$repo"
    RUSTFLAGS="--remap-path-prefix=$HOME=/home --remap-path-prefix=$PWD=/src" \
    cargo build --frozen --release -j2 --manifest-path bootloader/uefi/Cargo.toml \
        --target-dir "$target" --target aarch64-unknown-uefi \
        -Zbuild-std=core,alloc,compiler_builtins -Zbuild-std-features=compiler-builtins-mem
)
if [[ ! $kernel -ef $esp/System/kernel.bin ]]; then
    cp "$kernel" "$esp/System/kernel.bin"
fi
cp "$target/aarch64-unknown-uefi/release/anyos-uefi-boot.efi" "$2"
