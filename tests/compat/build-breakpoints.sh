#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Run debugbp natively as a debug-capable guest user (exit 0 with matching
# addresses). Run each PE via wxe run without a debugger (SIGTRAP, exit 133).
set -euo pipefail
out=${1:-.}
root=$(cd "$(dirname "$0")/../.." && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir -p "$out" "$work/src"
cp "$root/tests/compat/debug_breakpoint.rs" "$work/src/main.rs"
cat > "$work/Cargo.toml" <<EOF
[package]
name = "debugbp"
version = "0.1.0"
edition = "2021"
[dependencies]
anyos_std = { path = "$root/libs/stdlib" }
[profile.release]
panic = "abort"
[workspace]
EOF
cat > "$work/build.rs" <<'EOF'
fn main() {
    println!("cargo:rustc-link-arg=-T{}", std::env::var("ANYOS_LINK_LD").unwrap());
}
EOF
ANYOS_LINK_LD="$root/libs/stdlib/link.ld" cargo build --quiet --offline \
    --manifest-path "$work/Cargo.toml" --release --target "$root/x86_64-anyos-user.json" \
    --target-dir "$work/target" -Zbuild-std=core,alloc -Zbuild-std-features=compiler-builtins-mem
"$root/build/buildsystem/anyelf" bin "$work/target/x86_64-anyos-user/release/debugbp.elf" "$out/debugbp"

cat > "$work/entry.c" <<'EOF'
__declspec(dllimport) __declspec(noreturn) void __stdcall ExitProcess(unsigned);
void entry(void) {
    __debugbreak();
    ExitProcess(77); // Unhandled breakpoints must not resume execution.
}
EOF
for bits in 32 64; do
    if [[ $bits == 32 ]]; then
        arch=i386; target=i686; machine=x86; symbol=ExitProcess@4
    else
        arch=i386:x86-64; target=x86_64; machine=x64; symbol=ExitProcess
    fi
    printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS "$symbol" > "$work/kernel32.def"
    llvm-dlltool -m "$arch" -k -d "$work/kernel32.def" -l "$work/kernel32.lib"
    clang --target="$target-pc-windows-msvc" -ffreestanding -O2 -c "$work/entry.c" -o "$work/entry.obj"
    lld-link "/machine:$machine" "/out:$out/break$bits.exe" /nodefaultlib /subsystem:console \
        /entry:entry "$work/entry.obj" "$work/kernel32.lib"
done
