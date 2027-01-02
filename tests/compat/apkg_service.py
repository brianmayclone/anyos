"""Verify an offline update and an online retry with apkgd in one guest."""
import json
import os
from pathlib import Path
import re
import tempfile
import time

from common_base import ROOT, overlay
from linux_gui import boot, parser
from run import check


INDEX = "/System/var/apkg/index.json"
MARKER = "offline-cache-probe"


def exercise(g, personal):
    ready = b"apkgd: ready"
    if ready not in g.log.read_bytes():
        g.wait(ready, 30)
    if personal:
        g.open_terminal()
    uid = b"1000" if personal else b"0"
    login = rb"(?:authentication complete, uid=|identity switched to uid=|authenticated as \w+\(uid=)"
    check(re.search(login + uid + rb"\b", g.log.read_bytes()), "wrong uid")
    if personal:
        g.command("apkg mirror add https://example.invalid", expected_status=1)
        g.command("apkg mirror remove https://anyos-pkg.web.app", expected_status=1)
        g.command("grep -q example.invalid /System/etc/apkg/mirrors.conf", expected_status=1)
        g.command("grep -q anyos-pkg /System/etc/apkg/mirrors.conf")
    g.command(f"grep -q {MARKER} {INDEX}")
    for label, link, delay, status in [("offline", "off", 3, 1), ("online", "on", 11, 0)]:
        g.send("set_link n0 " + link)
        time.sleep(delay)
        start = g.log.stat().st_size
        try:
            g.command("apkg update", timeout=120, expected_status=status)
        finally:
            g.screenshot(label)
        log = g.log.read_bytes()[start:]
        tids = re.findall(rb"spawn: '/System/bin/apkg' -> T(\d+) ", log)
        check(tids, f"{label} missing apkg process")
        result = re.search(rb"exit: tid=" + tids[-1] + rb" parent=\d+ code=(-?\d+) ", log)
        check(result and int(result[1]) == status, f"{label} wrong apkg exit")
        # Only a successful refresh may replace the pre-existing catalog.
        g.command(f"grep -q {MARKER} {INDEX}", expected_status=1 if status == 0 else 0)
        g.command(f"grep -q generated {INDEX}")
        g.command(f"grep -q surf {INDEX}")
        print(f"PASS uid={uid.decode()} {label} apkg T{tids[-1].decode()} exit {status}", flush=True)


if __name__ == "__main__":
    cli = parser()
    account = cli.add_mutually_exclusive_group()
    account.add_argument("--personal", "--normal", action="store_true")
    account.add_argument("--root", dest="personal", action="store_false")
    cli.set_defaults(personal=False)
    cli.add_argument("--base", type=Path, default=ROOT / "clean")
    cli.add_argument("--binaries", type=Path, required=True, help="directory with apkg, apkgd and svc")
    cli.add_argument("--config", type=Path, default=Path("sysroot/System/etc/svc/apkgd"))
    args = cli.parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    os.environ.setdefault("ANYOS_VM_PREVIEW_LABEL", "Codex Store/apkgd Offline und Online #3177")
    base = args.base.resolve()
    print(json.loads((base / "manifest.json").read_text())["commit"], flush=True)
    files = [((args.binaries / name).resolve(), "/System/bin/" + name)
             for name in ("apkgd", "apkg", "svc")]
    files.append((args.config.resolve(), "/System/etc/svc/apkgd"))
    with tempfile.TemporaryDirectory() as work:
        cached = Path(work) / "index.json"
        catalog = json.loads(Path("sysroot/System/etc/apkg/index.json").read_text())
        catalog["generated"] = "2024-01-01T00:00:00"
        catalog["repository"] = MARKER
        cached.write_text(json.dumps(catalog, indent=2))
        files.append((cached, INDEX))
        disk = Path(work) / "test.qcow2"
        overlay(base, disk, files)
        with boot(args, disk, online=True, fresh=True, standard_user=args.personal) as guest:
            exercise(guest, args.personal)
