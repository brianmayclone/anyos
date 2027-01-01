#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Exercise the driver's actual CNG exports on an x86-64 host.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
cat >"$tmp/Cargo.toml" <<EOF
[workspace]
[package]
name = "nt-cng-test"
version = "0.1.0"
edition = "2021"
[lib]
path = "$here/cng.rs"
[dependencies]
aes = { version = "=0.9.4", default-features = false, features = ["zeroize"] }
sha2 = { version = "=0.10.9", default-features = false, features = ["force-soft"] }
zeroize = { version = "1", default-features = false, features = ["alloc"] }
EOF
cargo test --manifest-path "$tmp/Cargo.toml" --lib --offline
