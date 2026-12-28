#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Create two Windows probes and their anyOS peer in the specified folder.
set -euo pipefail
out=${1:?output directory}
root=$(cd "$(dirname "$0")/../.." && pwd)
here="$root/tests/compat"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir -p "$out" "$work/src"
for bits in 32 64; do
    if [[ $bits == 32 ]]; then arch=i386 target=i686 machine=x86
    else arch=i386:x86-64 target=x86_64 machine=x64; fi
    library() {
        local dll=$1
        shift
        local names=("$@")
        if [[ $bits == 64 ]]; then names=("${names[@]%@*}"); fi
        printf '%s\n' "LIBRARY $dll.dll" EXPORTS "${names[@]}" >"$work/$dll.def"
        llvm-dlltool -m "$arch" -k -d "$work/$dll.def" -l "$work/$dll.lib"
    }
    job=()
    if [[ $bits == 64 ]]; then
        job=(GetModuleFileNameW CreateJobObjectW SetInformationJobObject AssignProcessToJobObject
            CreateProcessW ResumeThread WaitForSingleObject GetExitCodeProcess TerminateProcess)
    fi
    library kernel32 GlobalAlloc@8 GlobalLock@4 GlobalUnlock@4 GlobalSize@4 GlobalFree@4 \
        GetModuleHandleW@4 GetCommandLineW@0 ExitProcess@4 "${job[@]}"
    library user32 CreateWindowExW@48 DestroyWindow@4 OpenClipboard@4 CloseClipboard@0 \
        EmptyClipboard@0 SetClipboardData@8 GetClipboardData@4 IsClipboardFormatAvailable@4
    clang --target="$target-pc-windows-msvc" -Os -ffreestanding -fshort-wchar -fno-stack-protector \
        -Wall -Wextra -Werror -c "$here/windows_clipboard_data.c" -o "$work/probe.obj"
    lld-link /machine:"$machine" /nodefaultlib /entry:entry /subsystem:console \
        /out:"$out/clip$bits.exe" "$work/probe.obj" "$work/kernel32.lib" "$work/user32.lib"
done

cp "$here/native_clipboard_data.rs" "$work/src/main.rs"
cat >"$work/Cargo.toml" <<TOML
[package]
name = "clipnative"
version = "0.1.0"
edition = "2021"
[dependencies]
anyos_std = { path = "$root/libs/stdlib" }
libcompositor_client = { path = "$root/libs/libcompositor_client" }
[profile.release]
panic = "abort"
[workspace]
TOML
echo 'fn main() { println!("cargo:rustc-link-arg=-T{}", std::env::var("ANYOS_LINK_LD").unwrap()); }' >"$work/build.rs"
ANYOS_LINK_LD="$root/libs/stdlib/link.ld" cargo build --quiet --offline \
    --manifest-path "$work/Cargo.toml" --release --target "$root/x86_64-anyos-user.json" \
    --target-dir "$work/target" -Zbuild-std=core,alloc -Zbuild-std-features=compiler-builtins-mem
"${ANYELF:-$root/build/buildsystem/anyelf}" bin "$work/target/x86_64-anyos-user/release/clipnative.elf" "$out/clipnative"
