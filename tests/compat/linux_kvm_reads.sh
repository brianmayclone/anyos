#!/usr/bin/env bash
# Linux reference for linux_small_reads.c. Run as a regular user with KVM.
# Uses a readable Ubuntu kernel and matching installed .ko.zst modules.
set -euo pipefail
umask 077
probe=$(realpath "${1:?static path to linux_small_reads binary}")
kernel=$(realpath "${2:?readable Linux kernel image}")
release=${3:-$(uname -r)}
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
cd "$work"
mkdir -p root/{bin,tmp,dev,sys,proc}
cp "$probe" root/small
cp "$(command -v busybox)" root/bin/
for module in libahci ahci nls_utf8 exfat; do
    zstd -dc "$(modinfo -k "$release" -n "$module")" > "root/$module.ko"
done
cat > root/init <<'INIT'
#!/bin/busybox sh
/bin/busybox --install -s /bin
export PATH=/bin
mount -t devtmpfs dev /dev
mount -t proc proc /proc
mount -t sysfs sys /sys
for m in libahci ahci nls_utf8 exfat; do insmod /$m.ko; done
sleep 2
if mount -t exfat -o iocharset=utf8 /dev/sda /tmp; then
    cat /proc/mounts
    /small
    umount /tmp
fi
poweroff -f
INIT
chmod +x root/init
(cd root && find . | cpio -o -H newc > ../initrd)
truncate -s 16G base.raw
mkfs.exfat -c 4096 base.raw
qemu-img create -f qcow2 -F raw -b base.raw test.qcow2
# Mirror linux_gui.boot(fresh=True, cpus=4). The Linux guest boots an
# initramfs through OVMF, with only the test file living on exFAT.
timeout 60 qemu-system-x86_64 -enable-kvm -cpu host -smp 4 -m 6144 \
    -display none -vga std -no-reboot \
    -drive if=pflash,readonly=on,format=raw,file="${OVMF:-/usr/share/qemu/OVMF.fd}" \
    -drive if=none,id=os,format=qcow2,file=test.qcow2 \
    -device ahci,id=ahci0 -device ide-hd,drive=os,bus=ahci0.0 \
    -serial stdio -monitor none -netdev user,id=n0,restrict=on \
    -device virtio-net-pci,netdev=n0 -kernel "$kernel" -initrd initrd \
    -append 'console=ttyS0 panic=1' | tee serial.log
grep -aq '^/dev/sda /tmp exfat ' serial.log
grep -aq '^SMALL_OK' serial.log
