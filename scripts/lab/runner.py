#!/usr/bin/env python3
"""Run a list of anyOS tests in QEMU/KVM on the computer this file lies on.

    python3 runner.py JOB.json OUTPUT

It needs nothing but Python and QEMU, because it is copied to rented computers.
Every guest has a deadline of its own and dies with this process, so nothing
stays behind when the connection to the rented computer breaks.

JOB.json:
    image      disk image of anyOS, never written to
    firmware   OVMF file
    devices    PCI addresses that are handed to the guest, such as 0000:0d:00.0
    memory     MiB, 4096
    files      other files of the tests, named @files/NAME in "qemu"
    tests      list of {name, expect, fail, timeout, patience, devices, qemu, restart}

"restart" starts the computer again after the test. It is for guests that get
its only network card, because nobody can reach it before that.
"""
import ctypes
import json
import os
from pathlib import Path
import re
import shutil
import signal
import socket
import subprocess
import sys
import tempfile
import time

PCI = Path("/sys/bus/pci")
# A graphics card that a guest has used may need a restart of the computer.
# /run is empty after every start, so this file disappears with it.
USED = Path("/run/anyos-lab-card-used")
FAIL = "KERNEL PANIC"
LONGEST = 3600
GUARD = "anyos-lab-guard"


class Monitor:
    """The control connection of QEMU"""

    def __init__(self, path, wait=10):
        self.socket = socket.socket(socket.AF_UNIX)
        self.socket.settimeout(wait)
        end = time.monotonic() + wait
        while True:
            try:
                self.socket.connect(str(path))
                break
            except (FileNotFoundError, ConnectionRefusedError):
                if time.monotonic() > end:
                    raise
                time.sleep(.05)
        self.lines = self.socket.makefile()
        self.lines.readline()
        self.ask("qmp_capabilities")

    def ask(self, command, **arguments):
        self.socket.sendall(json.dumps({"execute": command, "arguments": arguments}).encode() + b"\n")
        for line in self.lines:
            answer = json.loads(line)
            if "error" in answer:
                raise RuntimeError(answer["error"]["desc"])
            if "return" in answer:
                return answer["return"]
        raise RuntimeError("QEMU closed the connection")


def hand_over(addresses, pci=PCI):
    """Give devices to vfio-pci. All devices of a group have to be named."""
    for address in addresses:
        if not re.fullmatch(r"[0-9a-f]{4}:[0-9a-f]{2}:[0-9a-f]{2}\.[0-7]", address):
            raise SystemExit(f"{address} is no PCI address")
        device = pci / "devices" / address
        if not device.exists():
            raise SystemExit(f"There is no device {address}")
        group = device / "iommu_group/devices"
        if not group.exists():
            raise SystemExit("The IOMMU of this computer is off")
        for other in group.iterdir():
            bridge = (other / "class").read_text().startswith("0x0604")
            if other.name not in addresses and not bridge:
                raise SystemExit(f"{address} shares its group with {other.name}, name that device as well")
    subprocess.run(["modprobe", "vfio-pci"], check=True)  # not loaded after a start
    for address in addresses:
        device = pci / "devices" / address
        driver = device / "driver"
        if driver.exists() and driver.resolve().name == "vfio-pci":
            continue
        (device / "driver_override").write_text("vfio-pci")
        if driver.exists():
            (driver / "unbind").write_text(address)
        (pci / "drivers_probe").write_text(address)
        if not driver.exists() or driver.resolve().name != "vfio-pci":
            raise SystemExit(f"{address} was not given to vfio-pci")


def guard(seconds):
    """Restart this computer if it is still busy with a device then, whatever hangs."""
    subprocess.run(["systemctl", "stop", GUARD + ".timer"], stderr=subprocess.DEVNULL)
    if seconds:
        subprocess.run(["systemd-run", "--quiet", "--collect", "--unit", GUARD, f"--on-active={int(seconds)}",
                        "systemctl", "reboot", "--force"], check=True)


def die_with_parent():
    ctypes.CDLL(None).prctl(1, signal.SIGKILL, 0, 0, 0)


def command_for(job, test, folder, work, overlay):
    devices = test.get("devices", job.get("devices", []))
    command = ["qemu-system-x86_64", "-enable-kvm", "-cpu", "host", "-smp", str(job.get("cores", 4)),
               "-m", str(job.get("memory", 4096)), "-machine", "q35", "-display", "none", "-vga", "std",
               "-nic", job.get("network", "none"), "-no-reboot", "-serial", f"file:{folder / 'serial.log'}",
               "-qmp", f"unix:{work / 'qmp'},server=on,wait=off",
               "-drive", f"if=pflash,readonly=on,format=raw,file={job['firmware']}",
               "-drive", f"if=none,id=os,format=qcow2,cache=unsafe,file={overlay}",
               "-device", "ide-hd,drive=os,bus=ide.0,bootindex=0"]
    for address in devices:
        command += ["-device", f"vfio-pci,host={address}"]
    files = str(Path(job.get("files_at", ".")).resolve())
    return command + [word.replace("@files", files) for word in test.get("qemu", [])], devices


def stop(guest, monitor, patience):
    """Press the power button until the guest is off. Only a guest that does not
    listen is ended. Without a desktop anyOS listens from the second minute on."""
    if guest.poll() is not None:
        return "by itself"
    end = time.monotonic() + patience
    while monitor and time.monotonic() < end:
        try:
            monitor.ask("system_powerdown")
        except (OSError, RuntimeError, ValueError):
            pass
        try:
            guest.wait(min(3, max(end - time.monotonic(), .1)))
            return "switched off"
        except subprocess.TimeoutExpired:
            pass
    guest.kill()
    guest.wait()
    return "ended hard"


def run_test(job, test, folder, started=None):
    """Result of one test. started(command) may extend the command, see lab.py."""
    folder.mkdir(parents=True, exist_ok=True)
    log = folder / "serial.log"
    log.write_bytes(b"")
    image = Path(job["image"]).resolve()
    limit = min(test.get("timeout", 120), LONGEST)
    result = {"name": test["name"], "result": "timeout"}
    with tempfile.TemporaryDirectory(prefix="anyos-lab-", dir=job.get("work")) as work:
        work = Path(work)
        overlay = work / "disk.qcow2"
        subprocess.run(["qemu-img", "create", "-q", "-f", "qcow2", "-F", job.get("format", "raw"), "-b", image, overlay],
                       check=True)
        command, devices = command_for(job, test, folder, work, overlay)
        if devices:
            if USED.exists():
                return result | {"result": "restart needed"}
            guard(limit + 400)
            hand_over(devices)
            USED.touch()
        attach = started(command) if started else None
        begin = time.monotonic()
        monitor = None
        with (folder / "qemu.log").open("wb") as said:
            guest = subprocess.Popen(command, stdout=said, stderr=said, preexec_fn=die_with_parent)
        try:
            if attach:
                attach(guest, log)
            monitor = Monitor(work / "qmp")
            while time.monotonic() - begin < limit:
                gone = guest.poll() is not None
                text = log.read_text(errors="replace")
                if re.search(test.get("fail", FAIL), text) or re.search(FAIL, text):
                    result["result"] = "FAIL"
                elif re.search(test["expect"], text):
                    result["result"] = "PASS"
                elif gone:
                    result["result"] = "guest stopped"
                else:
                    time.sleep(.2)
                    continue
                break
            result["seconds"] = round(time.monotonic() - begin, 1)
            if guest.poll() is None:
                try:
                    monitor.ask("screendump", filename=str(folder / "screen.png"), format="png")
                except (RuntimeError, OSError) as error:
                    result["screen"] = str(error)
        except OSError as error:
            result.update(result="QEMU did not start", reason=str(error))
        finally:
            result["end"] = stop(guest, monitor, test.get("patience", 90 if devices else 5))
            if devices:
                # Refused memory accesses of the device are in there.
                with (folder / "host.log").open("wb") as said:
                    subprocess.run(["dmesg"], stdout=said, stderr=said)
                if not test.get("restart"):
                    guard(0)
    return result


def run(job, output, started=None):
    output.mkdir(parents=True, exist_ok=True)
    done = output / "result.json"
    done.unlink(missing_ok=True)
    results = []
    for test in job["tests"]:
        if not re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9._-]*", test["name"]):
            raise SystemExit(f"{test['name']!r} is no name for a test")
        results.append(run_test(job, test, output / test["name"], started))
        (output / test["name"] / "test.json").write_text(json.dumps(results[-1]) + "\n")
        if results[-1]["result"] == "restart needed":
            break
    # The file appears complete or not at all, lab.py waits for it.
    part = output / "result.part"
    part.write_text(json.dumps(results, indent=1) + "\n")
    part.replace(done)
    return results


if __name__ == "__main__":
    if len(sys.argv) != 3:
        raise SystemExit(__doc__)
    for tool in ("qemu-system-x86_64", "qemu-img"):
        if not shutil.which(tool):
            raise SystemExit(f"{tool} is missing")
    os.umask(0o077)
    for entry in run(json.loads(Path(sys.argv[1]).read_text()), Path(sys.argv[2]).resolve()):
        print(entry)
    if any(test.get("restart") for test in json.loads(Path(sys.argv[1]).read_text())["tests"]):
        os.sync()
        subprocess.run(["systemctl", "reboot"], check=True)
