"""Validate the tests on real hardware and render their page.

    python3 tests/compat/hardware_tests.py --write | --check

docs/hardware-tests.json has one entry for each test of a device in a computer. The
newest one of the same device in the same computer counts, older ones are kept. A
Windows driver and a driver of anyOS count separately. The
website reads that file, docs/hardware-tests.md is made from it.
"""
import argparse
from datetime import date
import json
from pathlib import Path
import re

ROOT = Path(__file__).resolve().parents[2]
DATA = ROOT / "docs/hardware-tests.json"
PAGE = DATA.with_suffix(".md")
DRIVERS = ROOT / "docs/driver-compatibility.json"
# What was tried. A function that is not named was not tried.
FUNCTIONS = {"boot-usb": "Start from USB stick", "boot": "Start from disk", "install": "Installation",
             "start": "Driver starts", "display": "Screen output", "2d": "2D acceleration", "3d": "3D acceleration",
             "compute": "Computing", "input": "Input", "storage": "Reads and writes", "network": "Network",
             "audio": "Sound", "usb": "USB devices", "sleep": "Sleep"}
RESULTS = {"works": "✓", "partly": "◐", "fails": "✗", "no driver": "–"}
BUSES = {"pci": r"[0-9A-F]{4}:[0-9A-F]{4}", "usb": r"[0-9A-F]{4}:[0-9A-F]{4}",
         "i2c": r"[0-9A-F]{4}:[0-9A-F]{4}|[A-Z]{3,4}[0-9A-F]{4}", "acpi": r"[A-Z]{3,4}[0-9A-F]{4}",
         "ps2": "", "": ""}  # the last one for a whole computer or an unknown device
COMPUTERS = {"rented": "Rented computer", "own": "Computer of the project", "volunteer": "Computer of a volunteer"}
# From strong to weak evidence
WAYS = {"direct": ("On the computer", "anyOS starts on the computer itself, we saw the result"),
        "passthrough": ("Handed to a VM", "Linux runs on the computer and hands the real device to anyOS in a virtual machine"),
        "report": ("Report", "Somebody else tried it and told us")}
PRIVATE = {"an address of a network card": r"(?i)\b[0-9a-f]{2}([:-][0-9a-f]{2}){5}\b",
           "a mail address": r"[\w.+-]+@[\w-]+\.\w+",
           "an IP address": r"\b\d{1,3}(\.\d{1,3}){3}\b",
           "a serial number": r"(?i)\bserial (no|number)|\bs/n\b|\bseriennummer"}
FIELDS = set("id device kind bus hwid driver computer owner way date version commit results notes evidence".split())
KINDS = ["graphics", "input", "storage", "network", "audio", "usb", "other", "computer"]


def validate(records, drivers):
    if not isinstance(records, list):
        raise ValueError("expected an array")
    ids = set()
    for i, r in enumerate(records):
        if not isinstance(r, dict) or set(r) != FIELDS:
            raise ValueError(f"invalid fields at row {i}")

        def require(condition, field):
            if not condition:
                raise ValueError(f"{r['id']}: {field}")

        for field in ("id", "device", "computer", "notes"):
            require(isinstance(r[field], str) and r[field] and r[field] == r[field].strip() and r[field].isprintable()
                    and "|" not in r[field], field)
        require(re.fullmatch(r"[a-z0-9][a-z0-9.-]*", r["id"]) and r["id"] not in ids, "invalid or repeated ID")
        ids.add(r["id"])
        require(r["kind"] in KINDS, "kind")
        require(r["bus"] in BUSES and re.fullmatch(BUSES[r["bus"]], r["hwid"]), "bus or hwid")
        found = set(r["results"].values()) if isinstance(r["results"], dict) else set()
        if r["driver"]:
            require(r["driver"] in drivers, "driver is not in driver-compatibility.json")
            require("no driver" not in found, "names a driver and says that there is none")
            require(drivers[r["driver"]] == "hardware" or found <= {"fails"},
                    "the driver list does not say that it was tested on hardware")
        else:
            require(r["kind"] == "computer" or found <= {"fails", "no driver"}, "something works without a driver")
        require(r["owner"] in COMPUTERS and r["way"] in WAYS, "owner or way")
        require(date.fromisoformat(r["date"]) <= date.today(), "date")
        require(re.fullmatch(r"\d+\.\d+\.\d+", r["version"]) and
                re.fullmatch(r"[0-9a-f]{10,40}" + ("|" if r["way"] == "report" else ""), r["commit"]), "version or commit")
        for what, pattern in PRIVATE.items():
            require(not re.search(pattern, json.dumps(r, ensure_ascii=False)), f"contains {what}")
        require(r["results"] and all(k in FUNCTIONS and v in RESULTS for k, v in r["results"].items()), "results")
        for path in r["evidence"]:
            require((ROOT / path).is_file(), f"{path} is missing")


def version(record):
    return [int(part) for part in record["version"].split(".")]


def title(r):
    return r["device"] if r["kind"] == "computer" else f"{r['device']} in {r['computer']}"


def named(r, windows):
    return r["device"] + (", with a Windows driver" if r["driver"] in windows else "")


def details(r):
    build = f"{r['version']}, `{r['commit'][:10]}`" if r["commit"] else r["version"]
    lines = [r["notes"], "", f"- **Owner** {COMPUTERS[r['owner']]}",
             f"- **Evidence** {WAYS[r['way']][1]}", f"- **Build** {build}, tested on {r['date']}"]
    if r["hwid"]:
        lines.insert(2, f"- **Device ID** `{r['hwid']}` ({r['bus'].upper()})")
    if r["driver"]:
        lines.append(f"- **Driver** [{r['driver']}](driver-compatibility.md#driver-{r['driver'].replace('.', '-')})")
    if r["evidence"]:
        lines.append("- **Test** " + ", ".join(f"[{p}](../{p})" for p in r["evidence"]))
    return lines


def render(records, windows=()):
    lines = ["<!-- Generated by tests/compat/hardware_tests.py. Edit hardware-tests.json. -->", "# Tests on real hardware", "",
             "What anyOS did on real devices, also when it failed. Devices that are not listed were not tried by us. "
             "[Driver compatibility](driver-compatibility.md) lists all drivers, with those that were only tested in "
             "virtual machines or against models.", "",
             "## How we test", "",
             "1. Every test uses a build whose source is public. Its version and commit are in the list.",
             "2. On rented computers a test runs without anybody there. It decides by itself whether the result is right, for "
             "example by comparing every pixel of a picture.",
             "3. A device in a rented computer is handed to anyOS in a virtual machine. The driver works with the real "
             "device then, but the start of the computer, its screen and its sleep are not tested.",
             "4. No test changes the firmware, the clocks, the voltage or the fans of a device.",
             "5. Failures stay in the list. The table shows the newest test of a device in a computer, older ones are "
             "folded below it.",
             "6. *Evidence* says how sure a result is: anyOS started on the computer itself, the device was handed to "
             "a virtual machine, or somebody else told us.", "",
             "✓ works · ◐ partly · ✗ fails · – anyOS has no driver · empty: not tried", ""]
    if not records:
        lines += ["No test is listed yet.", ""]
    for kind in KINDS:
        devices = {}
        for r in sorted((r for r in records if r["kind"] == kind), key=lambda r: (r["date"], version(r)), reverse=True):
            devices.setdefault((r["device"], r["bus"], r["hwid"], r["computer"], r["driver"] in windows), []).append(r)
        if not devices:
            continue
        devices = [devices[key] for key in sorted(devices)]
        used = [f for f in FUNCTIONS if any(f in tests[0]["results"] for tests in devices)]
        lines += [f"## {'USB' if kind == 'usb' else kind.capitalize()}", "",
                  "| Device | Computer | " + " | ".join(FUNCTIONS[f] for f in used) + " | Evidence | Tested | Version |",
                  "| --- |" + " --- |" * (len(used) + 4)]
        for r, *_ in devices:
            lines.append(f"| [{named(r, windows)}](#{r['id']}) | {r['computer']} | " +
                         " | ".join(RESULTS.get(r["results"].get(f), "") for f in used) +
                         f" | {WAYS[r['way']][0]} | {r['date']} | {r['version']} |")
        for newest, *older in devices:
            lines += ["", f"<a id=\"{newest['id']}\"></a>", f"### {title(newest | {'device': named(newest, windows)})}", "", *details(newest)]
            if older:
                lines += ["", f"<details><summary>Older tests: {len(older)}</summary>"]
                for r in older:
                    said = ", ".join(f"{FUNCTIONS[f]} {RESULTS[v]}" for f, v in r["results"].items())
                    lines += ["", f"**{r['date']}: {said}**", "", *details(r)]
                lines += ["", "</details>"]
        lines.append("")
    return "\n".join(lines).rstrip() + "\n"


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    what = parser.add_mutually_exclusive_group(required=True)
    what.add_argument("--write", action="store_true")
    what.add_argument("--check", action="store_true")
    args = parser.parse_args()
    example = {"id": "a", "device": "Card", "kind": "graphics", "bus": "pci", "hwid": "8086:1912", "driver": "d", "computer": "PC",
               "owner": "rented", "way": "passthrough", "date": "2026-12-28", "version": "0.5.1", "commit": "0" * 10,
               "results": {"start": "works", "3d": "fails"}, "notes": "Text.", "evidence": []}
    validate([example], {"d": "hardware"})
    later = example | {"id": "b", "version": "0.5.10", "results": {"3d": "works"}}
    page = render([example, later | {"version": "0.5.9", "id": "c"}, later])
    assert "| [Card](#b) | PC | ✓ | Handed to a VM | 2026-12-28 | 0.5.10 |" in page and "Older tests: 2" in page
    page = render([example, later | {"driver": "w"}], {"w"})
    assert "[Card](#a)" in page and "[Card, with a Windows driver](#b)" in page and "Older tests" not in page
    validate([example | {"way": "report", "commit": "", "results": {"3d": "fails"}}], {"d": "vm"})
    for right in ({"kind": "input", "bus": "i2c", "hwid": "ELAN0672", "driver": "", "results": {"input": "no driver"}},
                  {"kind": "input", "bus": "usb", "hwid": "046D:C52B"}, {"kind": "input", "bus": "ps2", "hwid": ""},
                  {"kind": "computer", "bus": "", "hwid": "", "driver": "", "computer": "Notebook with a Core i5 of 2015",
                   "results": {"boot-usb": "works"}}):
        validate([example | right], {"d": "hardware"})
    for wrong in ({"results": {}}, {"results": {"3d": "maybe"}}, {"hwid": "1912"}, {"driver": "x"}, {"driver": ""},
                  {"results": {"3d": "no driver"}}, {"commit": ""}, {"version": ""},
                  {"date": ""}, {"notes": "Card 00:11:22:aa:bb:cc."}, {"notes": "By a.b@example.org."},
                  {"notes": "Serial number 5."}, {"notes": "At 192.0.2.1."}):
        try:
            validate([example | wrong], {"d": "hardware"})
        except ValueError:
            continue
        raise AssertionError(f"accepted {wrong}")
    records = json.loads(DATA.read_text())
    drivers = json.loads(DRIVERS.read_text())
    validate(records, {d["id"]: d["tested"] for d in drivers})
    page = render(records, {d["id"] for d in drivers if d["basis"] == "windows"})
    if args.write:
        PAGE.write_text(page)
    elif not PAGE.is_file() or PAGE.read_text() != page:
        raise SystemExit("docs/hardware-tests.md is stale, run: python3 tests/compat/hardware_tests.py --write")
    print(f"{len(records)} tests on real hardware")


if __name__ == "__main__":
    main()
