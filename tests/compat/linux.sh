#!/bin/bash
# This script runs under Debian's Bash on the anyOS Linux ABI.
set -euo pipefail
test -s /etc/ld.so.cache
/sbin/ldconfig -p | grep 'libc.so.6'
test -L /lib/x86_64-linux-gnu/libz.so.1
uname -a
id
apt --version
cd /tmp
# Only the offline base brings a compiler. Debian's kernel headers cannot be
# installed later on a file system that ignores case, see docs/lxe/cli.md.
if command -v gcc; then
    # Rust brings gcc, but not make.
    if command -v make; then make --version; fi
    gcc --version
    cc --version
    echo 'int main(void) { return 0; }' > compat.c
    gcc -c compat.c -o compat.o
    test -s compat.o
else
    echo NO_COMPILER
fi
printf 'alpha\nbeta\n' > compat.txt
tar -czf compat.tar.gz compat.txt
rm compat.txt
tar -xzf compat.tar.gz
test "$(cat compat.txt | grep beta)" = beta
echo LXE_OK
