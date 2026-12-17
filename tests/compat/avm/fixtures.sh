#!/usr/bin/env bash
# Build test files in a new, empty staging directory. Never use live images.
set -euo pipefail
out=$(realpath -m "$1")
src=$(dirname "$(realpath "$0")")
mkdir "$out"
temp=$(mktemp -d)
trap 'rm -rf "$temp"' EXIT
(
  cd "$temp"
  mkdir cd
  nasm -f bin "$src/install.asm" -o system.bin
  nasm -f bin -DINSTALL "$src/install.asm" -o cd/boot.bin
  xorriso -as mkisofs -o "$out/avm.iso" -V AVMTEST -b boot.bin -no-emul-boot -boot-load-size 4 cd
)
# Sparse AVMDISK1 images with an 8 GiB logical capacity.
for name in primary secondary; do
  { printf 'AVMDISK1\0\0\0\0\2\0\0\0'; head -c 496 /dev/zero; } >"$out/$name.avmdisk"
done
for boot in iso disk; do
  cat >"$out/$boot.vm" <<EOF
memory=256
cpus=2
boot=$boot
disk=/primary.avmdisk
disk2=/secondary.avmdisk
EOF
done
echo 'iso=/avm.iso' >>"$out/iso.vm"
if [[ ${AVM_LOCK_TEST:-0} == 1 ]]; then
  repo=$(realpath "$src/../../..")
  clang -O2 -ffreestanding -fno-stack-protector -fno-pie -mno-red-zone -I "$repo/include" \
    -c "$src/lock.c" -o "$temp/lock.o"
  ld.lld -T "$repo/libs/stdlib/link.ld" --oformat=binary "$temp/lock.o" -o "$out/avmlock"
fi
if [[ -n ${2:-} ]]; then
  cp "$2" "$out/vmlinuz"
  mkdir -p "$temp/ramdisk/dev"
  cc -Os -static -s "$src/init.c" -o "$temp/ramdisk/init"
  (cd "$temp/ramdisk"; find . | cpio -o -H newc | gzip -n >"$out/initrd")
  printf 'memory=256\ncpus=2\nkernel=/vmlinuz\ninitrd=/initrd\n' >"$out/linux.vm"
fi
