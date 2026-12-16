#!/bin/bash
# Run only in the isolated Debian LXE self-hosting image.
set -eu
cd /opt/selfhost
export PATH="$PWD/rust/bin:/usr/bin:/bin:/usr/sbin:/sbin"
export CARGO_HOME="$PWD/cargo" HOME=/root TMPDIR=/tmp CARGO_BUILD_JOBS=2
rustc -V
cargo -V
cd /opt/kdrv
bash examples/drivers/pci_identity/build.sh /opt/kdrv/out
echo KDRV_SELFHOST_BUILD_OK
