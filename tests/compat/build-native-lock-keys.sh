#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
root=$(cd "$(dirname "$0")/../.." && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
cat >"$work/Cargo.toml" <<TOML
[package]
name = "lockkeys"
version = "0.1.0"
edition = "2021"
[[bin]]
name = "lockkeys"
path = "$root/tests/compat/native_lock_keys.rs"
[dependencies]
anyos_std = { path = "$root/libs/stdlib" }
libanyui_client = { path = "$root/libs/libanyui_client" }
[profile.release]
panic = "abort"
[workspace]
TOML
echo 'fn main() { println!("cargo:rustc-link-arg=-T{}", std::env::var("ANYOS_LINK_LD").unwrap()); }' >"$work/build.rs"
ANYOS_LINK_LD="$root/libs/stdlib/link.ld" cargo build --quiet --offline \
    --manifest-path "$work/Cargo.toml" --release --target "$root/x86_64-anyos-user.json" \
    --target-dir "$work/target" -Zbuild-std=core,alloc -Zbuild-std-features=compiler-builtins-mem
"${ANYELF:-$root/build/buildsystem/anyelf}" bin "$work/target/x86_64-anyos-user/release/lockkeys.elf" "${1:?output}"
