#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Offline PCIe function reset tests. Run with python3 tests/drivers/nt/pci_reset.py."""

from pathlib import Path
import subprocess
import tempfile


def main():
    here = Path(__file__).resolve().parent
    root = here.parents[2]
    pci = (root / "kernel/src/drivers/pci.rs").read_text()
    # Compile the actual declarations against simulated config I/O. Exclude all
    # port access, platform modules and the kernel's global PCI device list.
    def extract(first, last):
        start = pci.index(first)
        end = pci.index("\n}", pci.index(last, start))
        return pci[start:end + 2]

    source = "\n".join([
        "#![forbid(unsafe_code)]",
        extract("pub struct PciDevice {", "pub struct PciDevice {"),
        extract("fn read_bars(", "pub(crate) fn capability("),
        extract("pub(crate) fn reset_function(", "pub(crate) fn revalidate("),
        f'#[path = "{root / "kernel/src/drivers/pci/awake.rs"}"]\nmod awake;',
        (here / "pci_reset.rs.in").read_text(),
    ])
    with tempfile.TemporaryDirectory() as tmp:
        binary = Path(tmp) / "pci_reset"
        subprocess.run(["rustc", "--edition=2021", "--test", "-", "-o", binary],
                       input=source, text=True, cwd=root, check=True, timeout=60)
        subprocess.run([binary], check=True, timeout=10)


if __name__ == "__main__":
    main()
