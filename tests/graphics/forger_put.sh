#!/bin/sh
# Build Forger, libgl, libanyui and the VirGL driver for anyOS and print the --put
# options that place them into a guest: forger_guest.py $(forger_put.sh) ...
set -eu
cd "$(dirname "$0")/../.."
export RUSTFLAGS="-Awarnings"
flags="--release --quiet -j${JOBS:-3} --target $PWD/x86_64-anyos-user.json -Zbuild-std=core,alloc -Zbuild-std-features=compiler-builtins-mem"
out=build/check/put
tools=${ANYOS_BUILDSYSTEM:-build/buildsystem}
mkdir -p "$out"
nice -n 10 cargo build $flags --manifest-path libs/libgl/Cargo.toml --target-dir build/check/libgl >&2 & a=$!
nice -n 10 cargo build $flags --manifest-path drivers/gpu/virgl/Cargo.toml --target-dir build/check/virgl >&2 & b=$!
nice -n 10 cargo build $flags --manifest-path libs/libanyui/Cargo.toml --target-dir build/check/libanyui >&2 & d=$!
nice -n 10 cargo build $flags -p forger --features scenes --target-dir build/check/forger >&2 & c=$!
wait $a; wait $b; wait $c; wait $d
release=x86_64-anyos-user/release
"$tools/anyld" -q -o "$out/libgl.so" -e libs/libgl/exports.def "build/check/libgl/$release/liblibgl.a" >&2
"$tools/anyld" -q -o "$out/libanyui.so" -e libs/libanyui/exports.def "build/check/libanyui/$release/liblibanyui.a" >&2
"$tools/anyld" -q -o "$out/virgl.drv" -e drivers/gpu/virgl/exports.def "build/check/virgl/$release/libvirgl.a" >&2
"$tools/anyelf" bin "build/check/forger/$release/forger.elf" "$out/Forger" >&2
nice -n 10 rustc --edition 2021 -O -Awarnings --crate-type rlib --crate-name libforger \
    -o "$out/liblibforger.rlib" libs/libforger/src/lib.rs >&2
nice -n 10 rustc --edition 2021 -O -Awarnings --extern "libforger=$out/liblibforger.rlib" -o "$out/forger-textures" tools/forger-textures/main.rs >&2
"$out/forger-textures" "$out/textures" >&2
for name in logo materials coarse colors slopes stuff; do
    printf '%s ' "--put $out/textures/$name.tex /Applications/Forger.app/textures/$name.tex"
done
echo "--put $out/Forger /Applications/Forger.app/Forger --put $out/libgl.so /Libraries/libgl.so --put $out/libanyui.so /Libraries/libanyui.so --put $out/virgl.drv /System/Drivers/gpu/virgl.drv"
