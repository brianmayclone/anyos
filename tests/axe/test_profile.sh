#!/bin/sh
# Exercise the exact AXE envelope and guest crypto library on the host.
set -eu
root=$(cd "$(dirname "$0")/../.." && pwd)
scratch=$(mktemp -d)
trap 'rm -rf "$scratch"' EXIT
mkdir "$scratch/src"
cp "$root/bin/axe/src/store_record.rs" "$scratch/src/lib.rs"
cat >"$scratch/Cargo.toml" <<MANIFEST
[workspace]
[package]
name = "axe_profile"
version = "0.1.0"
edition = "2021"
[dependencies]
libtls = { path = "$root/libs/libtls", features = ["host"] }
MANIFEST
cargo +stable test --manifest-path "$scratch/Cargo.toml" --offline --release --lib
