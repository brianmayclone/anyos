#!/usr/bin/env python3
"""Try anyOS on test computers with real graphics cards, and end them again.

    lab.py run JOB.json --output DIR              in a virtual machine on this computer
    lab.py adopt NAME --number N --days D --hour EUR [--setup EUR]
    lab.py order NAME --product ID --cpu TEXT --days D [--buy]
    lab.py run JOB.json --on NAME --output DIR [--end]
    lab.py setup NAME                             Linux and QEMU, erases its first disk
    lab.py rescue NAME                            hardware reset into the rescue system
    lab.py restart NAME | end NAME | status | state | due

"order" only lets Hetzner check the order. With --buy it costs money: only after
the person who pays has said yes to this very computer. "due" notices when it is
ready. For a computer that a person has ordered, "adopt" writes its cost and its last
day into the book and tries to fix that day at the provider. If the provider
only cancels at once, "due" does it, which a timer of access.py calls. docs/hardware-lab.md describes the whole way.
"""
import argparse
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
sys.path[:0] = [str(HERE), str(ROOT / "tests/compat")]
import book
from far import Far
import hetzner
import rent
import runner
import runs

OVMF = "/usr/share/OVMF/OVMF_CODE_4M.fd"


def load(path):
    job = {"firmware": OVMF, "files": []} | json.loads(path.read_text())
    base = path.resolve().parent
    for key in ("image", "firmware"):
        job[key] = str((base / job[key]).resolve())
    job["files"] = [str((base / file).resolve()) for file in job["files"]]
    for test in job["tests"]:
        if "image" in test:
            raise SystemExit("A job has one image for all of its tests")
        if "expect" not in test or "name" not in test:
            raise SystemExit("Every test needs a name and what to expect")
    return job


def is_public(image):
    """Only states of anyOS that everybody can see may leave this computer."""
    manifest = Path(image).parent / "manifest.json"
    if not manifest.exists():
        raise SystemExit(f"{manifest} is missing. It has to name the commit of the image.")
    commit = json.loads(manifest.read_text())["commit"]
    if subprocess.run(["git", "-C", ROOT, "merge-base", "--is-ancestor", commit, "origin/main"],
                      stderr=subprocess.DEVNULL).returncode:
        raise SystemExit(f"{commit[:10]} is not on origin/main, this image stays here")


def run_here(job, output):
    if any(t.get("devices", job.get("devices")) for t in job["tests"]):
        raise SystemExit("The cards of this computer are never given to a guest")
    os.environ.setdefault("ANYOS_VM_PREVIEW_LABEL", "Lab/Hardware Lab")
    import vm_preview
    with (Path(os.environ.get("XDG_RUNTIME_DIR", "/tmp")) / "anyos-lab-vm").open("w") as one:
        import fcntl
        try:
            fcntl.flock(one, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError:
            raise SystemExit("Another guest of the lab is still running") from None
        job["files_at"] = str(gather(job, output))
        return runner.run(job, output, vm_preview.standalone_monitor)


def gather(job, output):
    folder = output / "files"
    shutil.rmtree(folder, ignore_errors=True)
    folder.mkdir(parents=True)
    for file in job["files"]:
        shutil.copy2(file, folder)
    return folder


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    orders = parser.add_subparsers(dest="order", required=True)
    p = orders.add_parser("run")
    p.add_argument("job", type=Path)
    p.add_argument("--output", type=Path, required=True)
    p.add_argument("--on", metavar="NAME", help="rented computer instead of this one")
    p.add_argument("--end", action="store_true", help="end the rented computer afterwards, whatever happens")
    p = orders.add_parser("order")
    p.add_argument("name")
    p.add_argument("--product", type=int, required=True, help="number of the offer in the auction")
    p.add_argument("--cpu", required=True, help="has to be part of the name of the processor")
    p.add_argument("--days", type=int, required=True, choices=range(1, 32), metavar="D")
    p.add_argument("--buy", action="store_true", help="really order, this costs money")
    p = orders.add_parser("adopt")
    p.add_argument("name")
    p.add_argument("--number", type=int, required=True, help="number of the computer at Hetzner")
    p.add_argument("--days", type=int, required=True)
    p.add_argument("--hour", type=float, required=True, help="price of an hour without VAT")
    p.add_argument("--setup", type=float, default=0, help="price of the setup without VAT")
    p.add_argument("--since", metavar="TIME", help="when the computer was handed over, such as 2026-12-28T14:00, now by default")
    for order in ("restart", "end", "setup", "rescue"):
        orders.add_parser(order).add_argument("name")
    orders.add_parser("status")
    orders.add_parser("due", help="end computers that are over their last day")
    orders.add_parser("state", help="the same and all runs as JSON")
    args = parser.parse_args()
    if args.order == "order":
        return rent.place(args)
    if args.order == "adopt":
        return rent.adopt(args)
    if args.order == "end":
        return rent.end(args.name)
    if args.order == "due":
        return rent.due()
    if args.order == "status":
        return rent.status()
    if args.order == "state":
        return print(json.dumps(rent.state()))
    if args.order == "setup":
        with book.opened() as pages:
            entry = rent.ready(pages, args.name)
        return Far(entry).setup()
    if args.order == "rescue":
        with book.opened() as pages:
            entry = rent.ready(pages, args.name)
        hetzner.rescue(entry["number"], hetzner.fingerprint((book.CONFIG / "key.pub").read_text()))
        hetzner.restart(entry["number"])
        # The rescue system has another key than the installed Linux.
        (book.STATE / f"hosts-{args.name}").unlink(missing_ok=True)
        return None
    if args.order == "restart":
        with book.opened() as pages:
            hetzner.restart(rent.ready(pages, args.name)["number"])
        return None
    if args.end and not args.on:
        parser.error("--end needs --on")
    output = args.output.resolve()
    output.mkdir(parents=True, exist_ok=True)
    try:
        job = load(args.job)
        with runs.recorded(job, args.job, args.on, output):
            if args.on:
                with book.opened() as pages:
                    entry = rent.ready(pages, args.on)
                if entry.get("blocked"):
                    raise SystemExit(f"{args.on} is over the limit of cost and only waits for its end")
                is_public(job["image"])
                results = Far(entry).run(job, output)
            else:
                results = run_here(job, output)
    finally:
        if args.end:
            rent.end(args.on)
    for r in results:
        print(f"{r['result']:14} {r['name']}, {r.get('seconds', 0)} s, guest {r.get('end', 'not started')}")
    return 0 if all(r["result"] == "PASS" for r in results) else 1


if __name__ == "__main__":
    sys.exit(main())
