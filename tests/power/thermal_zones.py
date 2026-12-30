"""Check ACPI zone numbering, units and missing readings through sysinfo."""
import json
import re
from pathlib import Path
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "compat"))
from common_base import DISK, overlay
from linux_gui import boot, parser
from overlay_files import inject_esp_kernel
from run import check, guest_diagnostics


def zone(index, value):
    # ThermalZone (TZnn) { Method (_TMP, 0) { Return (WordConst) } }
    body = f"TZ{index:02}".encode()
    if value is not None:
        body += b"\x14\x0a_TMP\x00\xa4\x0b" + value.to_bytes(2, "little")
    return b"\x5b\x85" + bytes([1 + len(body)]) + body


def verify_passive_power(output):
    # Even a hot firmware zone does not supply a CPU reading to the VM.
    fields = {
        b"CPU driver=": rb"hypervisor source=(unknown|mains|battery)",
        b"User profile=": rb"(saver|balanced|performance) requested profile=none",
        b"Load band=": rb"(normal|idle|sustained) software thermal limit=false",
        b"CPU temperature=": rb"unavailable",
        b"Capabilities ": rb"HWP=(true|false) CPPC=false APERF/MPERF=(true|false) hypervisor=true",
    }
    for prefix, pattern in fields.items():
        lines = [line for line in output.splitlines() if line.startswith(prefix)]
        check(len(lines) == 1 and re.fullmatch(pattern, lines[0][len(prefix):]),
              f"Unexpected power field {prefix!r}: {lines!r}")


def main():
    args = parser().parse_args()
    base = args.build.resolve()
    print("Baseline", json.loads((base / "manifest.json").read_text())["commit"])
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    # The firmware filter accepts 2733..3982 tenths of a kelvin.
    readings = [3332, None, 2732, 2733, 3983, 3982]
    with tempfile.TemporaryDirectory(dir=args.output) as tmp:
        table = Path(tmp) / "zones.aml"
        table.write_bytes(b"".join(zone(i, v) for i, v in enumerate(readings)))
        args.adjust_qemu = lambda cmd: cmd + ["-acpitable", f"sig=SSDT,data={table}"]
        disk = Path(tmp) / "zones.qcow2"
        overlay(base, disk, [])
        if args.kernel:
            inject_esp_kernel(base / DISK, disk, args.kernel.resolve())
        with boot(args, disk, fresh=True, cpus=2) as guest:
            output = guest.command("sysinfo --sensors", 30)
            power = guest.command("sysinfo --power", 30)
        diagnostics = guest_diagnostics(guest.log.read_bytes())
        check(not diagnostics, f"Guest diagnostics {diagnostics!r}")
        sensors = [line for line in output.splitlines() if line.startswith(b"Firmware sensor")]
        expected = [b"Firmware sensor 1: 60.0 C", b"Firmware sensor 4: 0.1 C",
                    b"Firmware sensor 6: 125.0 C"]
        check(sensors == expected, f"Unexpected thermal zones {sensors!r}")
        print("PASS sysinfo", sensors)
        verify_passive_power(power)
        print("PASS passive CPU with independent ACPI zones")


if __name__ == "__main__":
    main()
