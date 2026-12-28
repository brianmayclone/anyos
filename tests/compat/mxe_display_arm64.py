#!/usr/bin/env python3
"""Check MXE screen and window sizes on three disposable ARM64 QEMU disks.

Run from the repository root with a local full ARM64 MXE image and offline
anyOS build dependencies. The 2x case changes only the running guest snapshot
using AnyUI before launching the application. No changes survive QEMU exit.
"""
import argparse
import os
from pathlib import Path
import re
import subprocess
import tempfile
import time

from mxe_frameworks_arm64 import build, guest_test, repo
from mxe_native_arm64 import image


def build_scale_tool(work, anyelf):
    # This guest program is created only in the temporary test directory.
    (work / "Cargo.toml").write_text(f'''[package]
name = "mxe-dpi"
version = "0.1.0"
edition = "2021"
[workspace]
[[bin]]
name = "mxe-dpi"
path = "runner.rs"
[dependencies]
anyos_std = {{ path = "{repo}/libs/stdlib" }}
libanyui_client = {{ path = "{repo}/libs/libanyui_client" }}
[profile.release]
panic = "abort"
''')
    (work / "runner.rs").write_text('''#![no_std]
#![no_main]
use libanyui_client as ui;
anyos_std::entry!(main);

fn main() {
    if !ui::init() { anyos_std::process::exit(1); }
    ui::theme::set_scale_factor(200);
    for _ in 0..50 {
        anyos_std::process::sleep(100);
        if ui::theme::get_scale_factor() == 200 {
            anyos_std::println!("PASS guest scale 200");
            return;
        }
    }
    anyos_std::process::exit(2);
}
''')
    env = dict(os.environ, ANYOS_VERSION=(repo / "VERSION").read_text().strip(),
               RUSTFLAGS=f"-Awarnings -Clink-arg=-T{repo}/libs/stdlib/link.ld --remap-path-prefix={Path.home()}=/build")
    target = "aarch64-anyos-user"
    subprocess.run(["cargo", "build", "--release", "--offline", "--target", target + ".json",
                    "-Zbuild-std=core,alloc", "-Zbuild-std-features=compiler-builtins-mem",
                    "--manifest-path", work / "Cargo.toml", "-j", "2", "--target-dir", work / "build"],
                   cwd=repo, env=env, check=True)
    tool = work / "scale"
    subprocess.run([anyelf, "bin", work / "build" / target / "release/mxe-dpi.elf", tool], check=True)
    if os.fsencode(Path.home()) + b"/" in tool.read_bytes():
        raise RuntimeError("local home path in guest scale helper")
    return tool


def display_test(guest, width, height, scale):
    # Large TCG framebuffers take longer to redraw the account picker.
    guest.delay = max(guest.delay, .32)
    image.sign_in(guest)
    if f"virtio-gpu: display {width}x{height}".encode() not in guest.log.read_bytes():
        raise RuntimeError("guest did not start at the requested resolution")
    if scale == 2:
        if b"PASS guest scale 200" not in guest.command("/scale", 30):
            raise RuntimeError("guest did not enable 200% scaling")
        time.sleep(2)
    result = guest.command("mxe run /probe", 60)
    screen = re.search(rb"MXE screen (\d+)x(\d+) usable \d+x\d+ scale ([\d.]+) window ([\d.]+)", result)
    if not screen or b"PASS display" not in result:
        raise RuntimeError("missing display probe result")
    if tuple(map(float, screen.groups())) != (width / scale, height / scale, scale, scale):
        raise RuntimeError(screen[0].decode())
    owner = re.search(rb"spawn: '/System/bin/mxe' -> T(\d+) ", result)
    size = f"{300 * scale}x{180 * scale}".encode()
    serial = guest.log.read_bytes()
    if not owner or not re.search(rb"first_present tid=" + owner[1] + rb" win=\d+ size=" + size + rb"\b", serial):
        messages = [line for line in serial.splitlines() if b"first_present" in line or b"create_window" in line]
        raise RuntimeError(f"expected a {size!r} window from {owner}: {messages[-5:]!r}")
    print(f"PASS {width}x{height} {screen[0].decode()} presented {size.decode()}", flush=True)


def main():
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("tree", type=Path, help="full ARM64 System/mxe directory")
    base = Path("build/arm64")
    cli.add_argument("--host", type=Path)
    cli.add_argument("--kernel", type=Path, required=True)
    cli.add_argument("--image", type=Path, default=base / "anyos-mxe.img")
    cli.add_argument("--mkimage", type=Path, default=base / "tools/mkimage")
    cli.add_argument("--anyelf", type=Path, default=base / "mxe-guest/anyelf")
    args = cli.parse_args()
    with tempfile.TemporaryDirectory() as tmp:
        work = Path(tmp)
        program = work / "display"
        build(args.tree.resolve() / "root-arm64", work, program, [], source="display-arm64.m")
        tool = build_scale_tool(work, args.anyelf)
        for width, height, scale in ((1024, 768, 1), (1600, 1000, 1), (1920, 1200, 2)):
            with tempfile.TemporaryDirectory() as disk:
                def run(guest):
                    display_test(guest, width, height, scale)
                guest_test(Path(disk), program, args, run, resolution=(width, height),
                           scale_tool=tool if scale == 2 else None)


if __name__ == "__main__":
    main()
