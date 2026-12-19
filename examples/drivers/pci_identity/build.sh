#!/bin/bash
# Build this reviewed example into an ordinary directory, never a live driver path.
set -eu
src=$(cd "$(dirname "$0")" && pwd)
repo=$(cd "$src/../../.." && pwd)
out=${1:-"$repo/build/examples/pci-identity"}
case "${2:-}" in
    "") name=Identity; feature=() ;;
    --decline) name=Decline; feature=(--features decline) ;;
    *) echo "usage: $0 [OUT [--decline]]" >&2; exit 2 ;;
esac
mkdir -p "$out"
out=$(cd "$out" && pwd)
cd "$repo"
cc -std=c99 -O2 -D_POSIX_C_SOURCE=200809L buildsystem/anyelf/src/{anyelf,convert}.c -o "$out/anyelf"
# The driver needs RIP-relative accesses even when built for the kernel target.
# Keep the relocation records for anyelf to verify the six exported pointers.
export CARGO_ENCODED_RUSTFLAGS=$'-Crelocation-model=pic\x1f-Ccode-model=small\x1f-Clink-arg=--no-pie\x1f-Clink-arg=--emit-relocs\x1f-Clink-arg=-T'"$src/link.ld"
cargo build --offline --locked --release --manifest-path "$src/Cargo.toml" \
    --target "$repo/x86_64-anyos.json" --target-dir "$out/target" -Zjson-target-spec \
    -Zbuild-std=core -Zbuild-std-features=compiler-builtins-mem "${feature[@]}"
bundle="$out/$name.ddv"
mkdir -p "$bundle"
"$out/anyelf" kdrv "$out/target/x86_64-anyos/release/pci_identity.elf" \
    "$bundle/driver.kdrv" --relative-exports --abi 2
cp "$src/Info.conf" "$bundle/Info.conf"
(cd "$bundle" && sha256sum Info.conf driver.kdrv)
