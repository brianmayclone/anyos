#!/usr/bin/env bash
# Build the native UART module and a separate exact-match bundle per PCI ID.
set -euo pipefail
src=$(cd "$(dirname "$0")" && pwd)
repo=$(cd "$src/../../.." && pwd)
out=${1:-"$repo/build/driver-pci16550"}
mkdir -p "$out"
out=$(cd "$out" && pwd)
cd "$repo"
cc -std=c99 -O2 -D_POSIX_C_SOURCE=200809L buildsystem/anyelf/src/{anyelf,convert}.c -o "$out/anyelf"
export CARGO_ENCODED_RUSTFLAGS=$'-Crelocation-model=pic\x1f-Ccode-model=small\x1f-Clink-arg=--no-pie\x1f-Clink-arg=--emit-relocs\x1f-Clink-arg=-T'"$src/link.ld"
cargo build --offline --locked --release --manifest-path "$src/Cargo.toml" \
    --target "$repo/x86_64-anyos.json" --target-dir "$out/target" -Zjson-target-spec \
    -Zbuild-std=core -Zbuild-std-features=compiler-builtins-mem
"$out/anyelf" kdrv "$out/target/x86_64-anyos/release/pci16550.elf" \
    "$out/driver.kdrv" --relative-exports --abi 2
for id in 0002 0003 0004; do
    bundle="$out/PCI16550-1b36-$id.ddv"
    mkdir -p "$bundle"
    cp "$out/driver.kdrv" "$bundle/driver.kdrv"
    printf 'schema=2\narch=x86_64\nabi=2.0\nexec=driver.kdrv\ntype=serial\nmatch=1b36:%s\n' "$id" >"$bundle/Info.conf"
    # Preserve the already published package bytes for the initial release.
    if [[ ${2:-} != 0.4.2786 ]]; then
        printf 'live=1\n' >>"$bundle/Info.conf"
    fi
done
