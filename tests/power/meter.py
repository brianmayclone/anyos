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


def verify_removal(log):
    match = re.search(AVERAGE, log)
    check(match is not None, "missing average after removal")
    readings = re.findall(SAMPLE, log[:match.start()])
    kept = [(int(t), slot) for t, slot, level in readings if level == b"40000"]
    gone = [(int(t), slot) for t, slot, level in readings if level == b"30000"]
    check(len(kept) + len(gone) == len(readings), "charge changed")
    check(1 <= len(gone) <= 3 and len(kept) > len(gone), "missing removal")
    check(len({slot for _, slot in kept}) == len({slot for _, slot in gone}) == 1
          and kept[0][1] != gone[0][1], "unexpected slots")
    for (a, _), (b, _) in zip(kept, gone):
        check(abs(a - b) < 1000, "missing initial pair")
    for (a, _), (b, _) in zip(kept, kept[1:]):
        check(59900 <= b - a <= 61000, "missing or extra sample")
    first_single = kept[len(gone)][0]
    # Require five complete minute intervals with only the remaining pack.
    # The last pair precedes removal and cannot start this window.
    elapsed = int(match[1]) - first_single
    check(len(kept) - len(gone) >= 6 and 299900 <= elapsed <= 361000,
          f"average after {elapsed} ms from first single reading")
    check(int(match[2]) == 0, "removed battery counted as consumption")
    print(f"PASS {len(gone)} pairs, then {len(kept) - len(gone)} single readings, "
          f"0 mW at {int(match[1])} ms")


def verify_swap(log, *, same_slot=False):
    match = re.search(AVERAGE, log)
    check(match is not None, "missing average after slot change")
    readings = re.findall(SAMPLE, log[:match.start()])
    split = next((i for i, row in enumerate(readings) if row[2] == b"30000"), 0)
    check(1 <= split <= 3 and len(readings) >= split + 6, "missing slot transition or short interval")
    first = readings[0][1]
    second = readings[split][1]
    if same_slot:
        check(first == second == b"0", "replacement must use the original slot")
    else:
        check(first != second, "slot did not change")
    for i, (stamp, slot, charge) in enumerate(readings):
        expected = (first, b"40000") if i < split else (second, b"30000")
        check((slot, charge) == expected, "unexpected pack or charge")
        if i:
            check(59900 <= int(stamp) - int(readings[i-1][0]) <= 61000, "missing or extra sample")
    elapsed = int(match[1]) - int(readings[split][0])
    check(299900 <= elapsed <= 361000 and int(match[2]) == 0,
          f"average spans slot change or wrong duration: {elapsed} ms")
    where = "same" if same_slot else "other"
    print(f"PASS {split} readings then {len(readings)-split} in the {where} slot, 0 mW after {elapsed} ms")


UNIT_AVERAGE = rb"\[(\d+)\] \[ACPI\] battery: (\d+) (m[AW]) on average since mains power ended"


def verify_units(log):
    match = re.search(UNIT_AVERAGE, log)
    check(match is not None, "missing average after unit change")
    rows = re.findall(rb"\[(\d+)\] \[ACPI\] battery (\d+): ([^\r\n]+)", log[:match.start()])
    energy = b"40000 of 45000 mWh, 50000 when new, uses ? mW at 10000 mV"
    charge = b"4000 of 4500 mAh, 5000 when new, uses ? mA at 10000 mV"
    split = next((i for i, row in enumerate(rows) if row[2] == charge), 0)
    check(split > 0 and len(rows) >= split + 6, "missing unit change or short interval")
    for i, (stamp, slot, value) in enumerate(rows):
        check(slot == b"0" and value == (energy if i < split else charge), "unexpected slot or reading")
        if i:
            check(59900 <= int(stamp) - int(rows[i - 1][0]) <= 61000, "missing or extra sample")
    elapsed = int(match[1]) - int(rows[split][0])
    check(299900 <= elapsed <= 361000 and match[2] == b"0" and match[3] == b"mA",
          f"wrong first average after unit change: {match.groups()!r}, {elapsed} ms")
    print(f"PASS {split} mWh then {len(rows) - split} mAh readings, 0 mA after {elapsed} ms")


def main():
    cli = parser()
    mode = cli.add_mutually_exclusive_group()
    mode.add_argument("--empty", dest="model", action="store_const", const="empty", help="empty slot for one sample")
    mode.add_argument("--units", dest="model", action="store_const", const="units", help="change units in one slot")
    mode.add_argument("--swap", dest="model", action="store_const", const="swap", help="move occupancy to the other slot")
    mode.add_argument("--remove", dest="model", action="store_const", const="remove", help="remove a constant-charge pack")
    args = cli.parse_args()
    base = args.build.resolve(strict=True)
    print("Baseline", json.loads((base / "manifest.json").read_text())["commit"])
    args.output.mkdir(parents=True, exist_ok=True)
    model = args.model or "meter"
    table = args.output.resolve() / f"{model}.aml"
    subprocess.run(["iasl", "-p", table.with_suffix(""), HERE / f"{model}.asl"], check=True)
    args.adjust_qemu = lambda cmd: cmd + ["-acpitable", f"file={table}"]
    disk = args.image or base / "anyos-uefi.img"
    print("Snapshot", disk)
    with boot(args, disk, fresh=True, cpus=4) as guest:
        guest.wait(UNIT_AVERAGE if model == "units" else AVERAGE, 450 if model == "meter" else 570)
    log = (args.output / "verify.log").read_bytes()
    errors = guest_diagnostics(log)
    check(not errors, str(errors))
    if model == "units":
        verify_units(log)
    elif model in ("swap", "empty"):
        verify_swap(log, same_slot=model == "empty")
    elif model == "remove":
        verify_removal(log)
    else:
        verify(log)


if __name__ == "__main__":
    main()
