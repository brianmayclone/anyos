#!/usr/bin/env python3
"""Run a kernel build command with ANYOS_SOURCE set to the state of the sources.

The value is the commit, followed by "+" when files that go into the kernel
differ from it. It is empty when the sources are not a Git checkout. A
developer tool can then fetch exactly the sources of a running system.
"""
import os
from pathlib import Path
import subprocess
import sys

KERNEL_SOURCES = ["kernel", "drivers", "libs", "third_party", "Cargo.toml", "Cargo.lock",
                  "x86_64-anyos.json", "aarch64-anyos.json", "rust-toolchain.toml"]


def state(root):
    def git(*args):
        return subprocess.run(["git", "-C", str(root), *args], check=True, text=True,
                              stdout=subprocess.PIPE, stderr=subprocess.DEVNULL).stdout.strip()
    # An unpacked archive can lie inside another checkout.
    if not (root / ".git").exists():
        return ""
    try:
        commit = git("rev-parse", "HEAD")
        changed = git("--no-optional-locks", "status", "--porcelain", "--", *KERNEL_SOURCES)
    except (OSError, subprocess.CalledProcessError):
        return ""
    return commit + ("+" if changed else "")


if __name__ == "__main__":
    source = state(Path(__file__).resolve().parents[1])
    if len(sys.argv) == 1:
        print(source)
    else:
        os.environ["ANYOS_SOURCE"] = source
        os.execvp(sys.argv[1], sys.argv[1:])
