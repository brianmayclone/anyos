#!/usr/bin/env python3
"""Check read-only CRB and FIFO binding in Q35 guests with disposable TPM state."""
import argparse
from contextlib import contextmanager
import json
from pathlib import Path
import shlex
import subprocess
import sys
import tempfile
import time

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "compat"))
from common_base import ROOT, overlay
from linux_gui import boot


@contextmanager
def emulator(model, work):
    if model == "absent":
        yield []
        return
    sock = work / "control"
    cmd = ["swtpm", "socket", "--tpm2", "--tpmstate", f"dir={work}",
           "--ctrl", f"type=unixio,path={sock}", "--terminate"]
    with subprocess.Popen(cmd) as proc:
        try:
            for _ in range(100):
                if sock.is_socket():
                    break
                if proc.poll() is not None:
                    raise RuntimeError("swtpm exited during startup")
                time.sleep(.05)
            else:
                raise TimeoutError("swtpm did not create its control socket")
            yield ["-chardev", f"socket,id=control,path={sock}",
                   "-tpmdev", "emulator,id=chip,chardev=control",
                   "-device", f"tpm-{model},tpmdev=chip"]
        finally:
            proc.terminate()


def run(args, disk):
    for model in ("crb", "tis", "absent"):
        out = args.output / model
        out.mkdir(parents=True, exist_ok=True)
        with tempfile.TemporaryDirectory() as tmp:
            work = Path(tmp)
            with emulator(model, work) as extra:
                wrapper = work / "qemu"
                wrapper.write_text('#!/bin/sh\nexec qemu-system-x86_64 "$@" -machine q35 '
                                   + shlex.join(extra) + '\n')
                wrapper.chmod(0o700)
                options = argparse.Namespace(output=out, qemu=wrapper, ovmf=args.ovmf)
                with boot(options, disk, fresh=True, cpus=2) as guest:
                    rows = guest.command("devlist", 30).splitlines()
                    if not any(b"/dev/kbd" in row for row in rows):
                        raise RuntimeError("No HAL inventory returned")
                    devices = [row for row in rows if row.startswith(b"/dev/tpm")]
                    log = guest.log.read_bytes()
                    if model == "tis":
                        if (len(devices) != 1 or b"TPM 2.0 FIFO" not in devices[0]
                                or b"FIFO GetCapability family 2.0" not in log):
                            raise RuntimeError("FIFO driver failed to bind")
                    elif model == "crb":
                        if (len(devices) != 1 or b"TPM 2.0 CRB" not in devices[0]
                                or b"CRB GetCapability family 2.0" not in log):
                            raise RuntimeError("CRB driver failed to bind")
                    elif devices or b"[TPM2]" in log:
                        raise RuntimeError(f"Unexpected CRB probe for {model}")
                    print("PASS", model, flush=True)


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("--output", type=Path, required=True)
    cli.add_argument("--esp", type=Path, help="Optional test kernel ESP for this baseline")
    cli.add_argument("--ovmf", default="/usr/share/qemu/OVMF.fd")
    args = cli.parse_args()
    base = (ROOT / "current").resolve()
    print("Baseline", json.loads((base / "manifest.json").read_text())["commit"])
    with tempfile.TemporaryDirectory() as tmp:
        disk = Path(tmp) / "test.qcow2"
        overlay(base, disk, [])
        if args.esp:
            if args.esp.stat().st_size != 33554432:
                raise ValueError("Expected a complete 32 MiB ESP")
            subprocess.run(["qemu-io", "-f", "qcow2", "-c",
                            "write -q -s " + shlex.quote(str(args.esp)) + " 1048576 33554432",
                            disk], check=True)
        run(args, disk)
