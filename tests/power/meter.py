"""Check the first five-minute battery average in a fresh QEMU snapshot."""
import json
from pathlib import Path
import re
import subprocess
import sys

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent / "compat"))
from linux_gui import boot, parser
from run import check, guest_diagnostics

SAMPLE = rb"\[(\d+)\] \[ACPI\] battery ([01]): (\d+) of 45000 mWh, 50000 when new, uses \? mW at 11000 mV"
AVERAGE = rb"\[(\d+)\] \[ACPI\] battery: (\d+) mW on average since mains power ended"


def verify(log):
    match = re.search(AVERAGE, log)
    check(match is not None, "missing battery average")
    samples = re.findall(SAMPLE, log[:match.start()])
    check(len(samples) == 12, f"expected six pairs, got {samples!r}")
    pairs = []
    for a, b in zip(samples[::2], samples[1::2]):
        check({a[1], b[1]} == {b"0", b"1"}, "missing battery")
        high, low = sorted([int(a[2]), int(b[2])], reverse=True)
        check((40000 - high) * 15 == (30000 - low) * 10, "unexpected relative loss")
        pairs.append((int(a[0]), high + low))
    check(pairs[0][1] == 70000, "unexpected starting charge")
    for (t, charge), (later, left) in zip(pairs, pairs[1:]):
        check(later - t >= 59900 and left < charge, "early or unchanged reading")
    elapsed = pairs[-1][0] - pairs[0][0]
    loss = pairs[0][1] - pairs[-1][1]
    expected = loss * 3600000 // elapsed
    actual = int(match[2])
    # Serial timestamps follow the sample and may differ by a few ticks.
    check(elapsed >= 299900 and abs(expected - actual) <= max(1, expected // 1000),
          f"average {actual} mW, expected {expected} mW over {elapsed} ms")
    print(f"PASS {loss} mWh over {elapsed} ms, calculated {expected} mW, guest {actual} mW")


def main():
    args = parser().parse_args()
    base = args.build.resolve(strict=True)
    print("Baseline", json.loads((base / "manifest.json").read_text())["commit"])
    args.output.mkdir(parents=True, exist_ok=True)
    table = args.output.resolve() / "meter.aml"
    subprocess.run(["iasl", "-p", table.with_suffix(""), HERE / "meter.asl"], check=True)
    args.adjust_qemu = lambda cmd: cmd + ["-acpitable", f"file={table}"]
    with boot(args, base / "anyos-uefi.img", fresh=True, cpus=4) as guest:
        guest.wait(AVERAGE, 450)
    log = (args.output / "verify.log").read_bytes()
    errors = guest_diagnostics(log)
    check(not errors, str(errors))
    verify(log)


if __name__ == "__main__":
    main()
