#!/bin/sh
# Extract only the AOSP Bionic files needed for an isolated AXE test.
set -eu
cd "$(dirname "$0")"
out=${1:?pass an absolute scratch directory}
mkdir -p "$out/system/bin" "$out/system/lib64"
apex="$out/runtime.apex"
if [ ! -f "$apex" ]; then
  url=https://android.googlesource.com/platform/prebuilts/runtime/+/android-14.0.0_r1
  curl -fsSL "$url/mainline/runtime/apex/com.android.runtime-x86_64.apex?format=TEXT" -o "$apex.b64"
  base64 -d "$apex.b64" > "$apex"
fi
echo "f5c29f27b3d0cd0fe297e6f46dcbfba89485549086599348d90ca075f2eab3fa  $apex" | sha256sum -c -
unzip -p "$apex" apex_payload.img > "$out/payload.img"
(
  cd "$out"
  debugfs -R 'dump /bin/linker64 system/bin/linker64' payload.img
  chmod +x system/bin/linker64
  for lib in libc.so libdl.so libm.so; do
    debugfs -R "dump /lib64/bionic/$lib system/lib64/$lib" payload.img
    test -s "system/lib64/$lib"
  done
)
clang --target=x86_64-linux-android34 -fPIE -pie -nostdlib -ffreestanding \
    -fno-stack-protector -fuse-ld=lld -O2 -Wl,-e,_start,--dynamic-linker=/system/bin/linker64 \
    -L"$out/system/lib64" probe.c -lc -o "$out/system/bin/bionic-probe"
"$out/system/bin/linker64" --help >"$out/linker.log" 2>&1
LD_LIBRARY_PATH="$out/system/lib64" "$out/system/bin/linker64" \
    "$out/system/bin/bionic-probe" >"$out/probe.log" 2>&1
grep '^AXE_BIONIC_OK pid=' "$out/probe.log"
