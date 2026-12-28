#!/bin/sh
# Use a private host workspace so this test never changes the guest lockfile.
set -eu
root=$(cd "$(dirname "$0")/../.." && pwd)
scratch=$(mktemp -d)
trap 'rm -rf "$scratch"' EXIT
mkdir "$scratch/src"
cp "$root/tests/axe/fdroid.rs" "$scratch/src/main.rs"
cp "$root/bin/axe/src/repo.rs" "$root/bin/axe/src/web_pages.txt" "$root/bin/axe/src/signature.rs" "$scratch/src/"
cat >"$scratch/Cargo.toml" <<MANIFEST
[workspace]
[package]
name = "fdtest"
version = "0.1.0"
edition = "2021"
[dependencies]
anyos_std = { path = "$root/libs/stdlib", features = ["host"] }
libzip = { path = "$root/libs/libzip", features = ["host", "embedded"] }
libtls = { path = "$root/libs/libtls", features = ["host"] }
libaxe = { path = "$root/libs/libaxe" }
MANIFEST
cargo +stable run --manifest-path "$scratch/Cargo.toml" --offline --release -- "$@"
