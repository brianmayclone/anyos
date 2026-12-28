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
from datetime import datetime, timedelta, timezone
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import time

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
sys.path[:0] = [str(HERE), str(ROOT / "tests/compat")]
import book
import hetzner
import runner
import runs

FAR = os.environ.get("ANYOS_LAB_FAR", "/root/anyos-lab")
PAUSE = float(os.environ.get("ANYOS_LAB_PAUSE", 10))
# With serial numbers and addresses, so it is not for the public.
FACTS = """for word in "uname -a" "qemu-system-x86_64 --version" "lspci -nnk" "lsusb -t" "lsblk -o NAME,TRAN,SIZE,MODEL"; do
echo "== $word"; $word 2>&1; done
echo "== groups"; for d in /sys/kernel/iommu_groups/*/devices/*; do g=${d%/devices/*}; echo "${g##*/} ${d##*/}"; done | sort -n
echo "== board"; cat /sys/class/dmi/id/board_vendor /sys/class/dmi/id/board_name /sys/class/dmi/id/bios_version
echo "== iommu"; dmesg | grep -i -e dmar -e iommu"""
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


class Far:
    """A rented Linux computer, reached with the key that access.py made"""

    def __init__(self, entry):
        self.entry = entry
        self.host = "root@" + entry["address"]
        # Known hosts of the lab stay apart, rented addresses change owners.
        self.options = ["-o", "BatchMode=yes", "-o", "ConnectTimeout=10", "-o", f"IdentityFile={book.CONFIG / 'key'}", "-o", "StrictHostKeyChecking=accept-new",
                        "-o", f"UserKnownHostsFile={book.STATE / ('hosts-' + entry['name'])}"]

    def ssh(self, command, check=True):
        done = subprocess.run(["ssh", *self.options, self.host, command], capture_output=True, text=True)
        if check and done.returncode:
            raise SystemExit(f"{self.entry['name']} refused: {command[:80]}\n{done.stderr.strip()[-1500:]}")
        return done

    def copy(self, *paths, back=False):
        subprocess.run(["rsync", "-azS", "-e", "ssh " + " ".join(self.options), *paths], check=True)

    def restart(self):
        boot = "cat /proc/sys/kernel/random/boot_id"
        before = self.ssh(boot).stdout
        self.ssh("systemctl reboot", check=False)
        self.back(before)

    def back(self, before):
        end = time.monotonic() + 600
        while time.monotonic() < end:
            time.sleep(PAUSE)
            answer = self.ssh("cat /proc/sys/kernel/random/boot_id", check=False)
            if answer.returncode == 0 and answer.stdout != before:
                return
        raise SystemExit(f"The computer did not come back. Try: lab.py restart {self.entry['name']}")

    def fresh(self):
        """Restart Linux when a guest had the card since the last start."""
        if self.ssh(f"test -e {runner.USED}", check=False).returncode == 0:
            self.restart()

    def setup(self):
        """Linux with QEMU from the rescue system of Hetzner. The first disk is
        erased for it, NVMe before SATA. The others stay as they are."""
        installer = "/root/.oldroot/nfs/install/installimage"
        if self.ssh(f"test -x {installer}", check=False).returncode == 0:
            disks = json.loads(self.ssh("lsblk -J -d -b -o NAME,TYPE,TRAN,SIZE").stdout)["blockdevices"]
            disks = [d for d in disks if d["type"] == "disk" and d["tran"] in ("nvme", "sata")]
            if not disks:
                raise SystemExit("The computer has no disk that is known here")
            disk = min(disks, key=lambda d: (d["tran"] != "nvme", d["name"]))["name"]
            image = self.ssh("ls /root/images/Ubuntu-2404-*-amd64-base.tar.gz").stdout.split()[-1]
            print(f"Linux goes to {disk}")
            before = self.ssh("cat /proc/sys/kernel/random/boot_id").stdout
            self.ssh(f"export TERM=xterm; {installer} -a -n anyos-lab -r no -f no -t yes -d {disk} -i {image} "
                     "-p /boot:ext4:1G,/:ext4:all > /root/install.log 2>&1 || { tail -20 /root/install.log >&2; exit 1; }")
            self.ssh("systemctl reboot || reboot", check=False)
            # The new Linux has a new key. This is the only moment when it may change.
            (book.STATE / f"hosts-{self.entry['name']}").unlink(missing_ok=True)
            self.back(before)
        self.ssh("export DEBIAN_FRONTEND=noninteractive; apt-get -q update && apt-get -q install -y --no-install-recommends "
                 "qemu-system-x86 qemu-utils python3 rsync pciutils usbutils")
        self.ssh("mkdir -p /etc/default/grub.d && echo 'GRUB_CMDLINE_LINUX=\"$GRUB_CMDLINE_LINUX intel_iommu=on\"' "
                 "> /etc/default/grub.d/zz-anyos-lab.cfg && update-grub")
        self.restart()
        facts = book.STATE / f"facts-{self.entry['name']}.txt"
        facts.write_text(self.ssh(FACTS, check=False).stdout)
        facts.chmod(0o600)
        print(f"Ready. What the computer has: {facts}")

    def run(self, job, output):
        results = []
        self.ssh(f"mkdir -p {FAR}/files")
        self.copy(job["image"], f"{self.host}:{FAR}/image")
        self.copy(job["firmware"], f"{self.host}:{FAR}/firmware")
        self.copy(str(HERE / "runner.py"), *job["files"], f"{self.host}:{FAR}/files/")
        far = job | {"image": f"{FAR}/image", "firmware": f"{FAR}/firmware", "files_at": f"{FAR}/files", "work": FAR}
        for test in job["tests"]:
            self.fresh()
            here = output / "job.json"
            here.write_text(json.dumps(far | {"tests": [test]}))
            self.copy(str(here), f"{self.host}:{FAR}/job.json")
            # Goes on without this connection, the runner has its own deadline.
            self.ssh(f"cd {FAR} && rm -rf out && setsid nohup python3 files/runner.py job.json out "
                     "> runner.log 2>&1 < /dev/null &")
            end = time.monotonic() + min(test.get("timeout", 120), runner.LONGEST) + 180
            while self.ssh(f"test -e {FAR}/out/result.json", check=False).returncode:
                if time.monotonic() > end or self.ssh("pgrep -f files/runner.py", check=False).returncode == 1 \
                        and self.ssh(f"test -e {FAR}/out/result.json", check=False).returncode == 1:
                    raise SystemExit("No result. The computer said:\n" + self.ssh(f"tail -20 {FAR}/runner.log", check=False).stdout)
                time.sleep(5)
            self.copy(f"{self.host}:{FAR}/out/", f"{output}/")
            results += json.loads((output / "result.json").read_text())
        (output / "result.json").write_text(json.dumps(results, indent=1) + "\n")
        return results


def place(args):
    """Check an offer against the limit and order it, one computer at a time."""
    public = (book.CONFIG / "key.pub").read_text().strip()
    with book.opened() as pages:
        if any(not e.get("ended") for e in pages["computers"]):
            raise SystemExit("There is a computer already, see: lab.py status")
        found = hetzner.offer(args.product)
        print(", ".join(found["text"]))
        if args.cpu not in found["cpu"]:
            raise SystemExit(f"Refused: this is an {found['cpu']}, not {args.cpu}")
        if found["setup"]:
            raise SystemExit(f"Refused: the setup costs {found['setup']:.2f} EUR without VAT")
        start = book.now()
        entry = {"name": args.name, "number": None, "begin": start.isoformat(), "days": args.days, "hour": found["hour"],
                 "setup": 0, "latest": book.latest_end((start + timedelta(days=args.days)).date().isoformat()).isoformat()}
        gross = book.check(pages, entry)
        key = hetzner.fingerprint(public)
        if args.buy:
            # In the book first. If the answer gets lost, no second one is ordered.
            entry["transaction"] = "unknown"
            pages["computers"].append(entry)
            book.save(pages)
        try:
            answer = hetzner.order(args.product, key, args.buy)
        except SystemExit as error:
            if args.buy and ": 4" in str(error):  # refused for certain
                pages["computers"].remove(entry)
                book.save(pages)
            raise
        if args.buy:
            entry["transaction"] = answer["id"]
    print(f"{'Ordered' if args.buy else 'Hetzner would take this order'}: {found['hour'] * vat():.4f} EUR an hour, "
          f"{gross:.2f} EUR with VAT at most in {args.days} days")


def arrived(entry):
    """Fill in an ordered computer as soon as Hetzner has it ready."""
    if entry["transaction"] == "unknown":
        print(f"The answer to the order of {entry['name']} is missing. Look at https://robot.hetzner.com")
        return
    answer = hetzner.ordered(entry["transaction"])
    if answer["status"] == "cancelled":
        entry.update(ended=entry["begin"], refused=True)
    elif answer["status"] == "ready":
        entry.update(number=answer["server_number"], address=answer["server_ip"])
        day = (book.now() + timedelta(days=entry["days"])).date().isoformat()
        entry["latest"] = book.latest_end(day).isoformat()
        try:
            entry["provider_ends"] = hetzner.cancel(entry["number"], day)
        except SystemExit as error:
            print(error)  # The computer has to be in the book all the same.


def adopt(args):
    if args.days < 1 or args.days > 31:
        raise SystemExit("Between one day and 31 days")
    start = datetime.fromisoformat(args.since).astimezone(timezone.utc) if args.since else book.now()
    day = (book.now() + timedelta(days=args.days)).date().isoformat()
    entry = {"name": args.name, "number": args.number, "begin": start.isoformat(), "hour": args.hour,
             "setup": args.setup, "latest": book.latest_end(day).isoformat()}
    with book.opened() as pages:
        if any(e["name"] == args.name for e in pages["computers"]):
            raise SystemExit(f"The name {args.name} is in the book already")
        # In the book in any case: it is rented already and costs money.
        entry["address"] = hetzner.server(args.number)["server_ip"]
        entry["provider_ends"] = hetzner.cancel(args.number, day)
        try:
            gross = book.check(pages, entry)
            print(f"The month can cost {gross:.2f} EUR with VAT if the computer ends in time.")
        except SystemExit as error:
            entry["blocked"] = True
            print(f"{error}\nThe computer is in the book but cannot be used. End it: lab.py end {args.name}")
        pages["computers"].append(entry)
    if entry["provider_ends"]:
        print(f"{args.name} ends on {day} by itself.")
    else:
        print(f"WARNING: The provider did not take {day} as the end. Only this computer ends {args.name}, when it runs.")
    return 1 if entry.get("blocked") else 0


def due():
    """Called by a timer. A fault is written down for the page and "status"."""
    try:
        end_late()
    except BaseException as error:
        book.beat((str(error) or type(error).__name__).strip()[:300])
        raise
    book.beat()


def end_late():
    """End what is over its last day."""
    with book.opened() as pages:
        for entry in pages["computers"]:
            if entry["number"] is None and not entry.get("ended"):
                arrived(entry)
        late = [e for e in pages["computers"] if e["number"] and not e.get("ended") and datetime.fromisoformat(e["latest"]) <= book.now()]
        for entry in late:
            if entry.get("provider_ends"):
                entry["ended"] = entry["latest"]
    failed = []
    for entry in late:
        if not entry.get("ended"):
            try:
                end(entry["name"])
            except SystemExit as error:  # The others have to end all the same.
                failed.append(f"{entry['name']}: {error}")
    if failed:
        raise SystemExit("; ".join(failed))


def ready(pages, name):
    entry = book.find(pages, name)
    if entry.get("transaction") and entry["number"] is None:
        arrived(entry)
        if entry["number"] is None:
            raise SystemExit(f"{name} is ordered but not ready yet")
    return entry


def end(name):
    with book.opened() as pages:
        entry = ready(pages, name)
        hetzner.cancel(entry["number"], "now")
        entry["ended"] = book.now().isoformat()
        print(f"{name} is cancelled. It cost about {book.cost(entry, book.now()) * vat():.2f} EUR with VAT.")


def vat():
    return 1 + book.limit()["vat"] / 100


def status():
    with book.opened() as pages:
        month = book.now().isoformat()[:7]
        for e in pages["computers"]:
            state = "ended" if e.get("ended") else f"ends by {e['latest'][:16]} UTC"
            state += ", over the limit" if e.get("blocked") else ""
            moment = min(book.now(), book.last_moment(e))
            print(f"{e['name']}: {state}, {book.cost(e, moment) * vat():.2f} EUR so far, "
                  f"{book.cost(e, book.last_moment(e)) * vat():.2f} EUR at most")
        for warning in book.warnings(pages):
            print("WARNING:", warning)
        print(f"{month}: {book.planned(pages, month) * vat():.2f} EUR at most, limit {book.limit()['month']:.2f} EUR")


def state():
    """Everything that the page of the agents shows, without addresses and numbers of computers"""
    with book.opened() as pages:
        now, rules = book.now(), book.limit()
        month = now.isoformat()[:7]
        spent = sum(book.cost(e, min(now, book.last_moment(e))) for e in pages["computers"] if e["begin"].startswith(month))
        computers = [{"name": e["name"], "begin": e["begin"], "until": book.last_moment(e).isoformat(),
                      "over": bool(e.get("ended")) or (bool(e.get("provider_ends")) and book.last_moment(e) <= now),
                      "blocked": bool(e.get("blocked")), "waiting": e["number"] is None and not e.get("ended"),
                      "provider_ends": bool(e.get("provider_ends")), "hour": e["hour"] * vat(),
                      "spent": book.cost(e, min(now, book.last_moment(e))) * vat(),
                      "most": book.cost(e, book.last_moment(e)) * vat()} for e in reversed(pages["computers"])]
        return {"month": month, "limit": rules["month"], "spent": spent * vat(),
                "most": book.planned(pages, month) * vat(), "computers": computers, "runs": runs.listed(),
                "warnings": book.warnings(pages)}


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
        return place(args)
    if args.order == "adopt":
        return adopt(args)
    if args.order == "end":
        return end(args.name)
    if args.order == "due":
        return due()
    if args.order == "status":
        return status()
    if args.order == "state":
        return print(json.dumps(state()))
    if args.order == "setup":
        with book.opened() as pages:
            entry = ready(pages, args.name)
        return Far(entry).setup()
    if args.order == "rescue":
        with book.opened() as pages:
            entry = ready(pages, args.name)
        hetzner.rescue(entry["number"], hetzner.fingerprint((book.CONFIG / "key.pub").read_text()))
        hetzner.restart(entry["number"])
        # The rescue system has another key than the installed Linux.
        (book.STATE / f"hosts-{args.name}").unlink(missing_ok=True)
        return None
    if args.order == "restart":
        with book.opened() as pages:
            hetzner.restart(ready(pages, args.name)["number"])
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
                    entry = ready(pages, args.on)
                if entry.get("blocked"):
                    raise SystemExit(f"{args.on} is over the limit of cost and only waits for its end")
                is_public(job["image"])
                results = Far(entry).run(job, output)
            else:
                results = run_here(job, output)
    finally:
        if args.end:
            end(args.on)
    for r in results:
        print(f"{r['result']:14} {r['name']}, {r.get('seconds', 0)} s, guest {r.get('end', 'not started')}")
    return 0 if all(r["result"] == "PASS" for r in results) else 1


if __name__ == "__main__":
    sys.exit(main())
