#!/usr/bin/env python3
"""Check the LibreOffice macOS download through Store on a clean English desktop.

Use an installed NVMe image with MXE and Store built from the same catalog.
The test installs in a disposable snapshot and optionally opens the installed app.
"""
from pathlib import Path
import re
import tempfile
import time

from linux_gui import boot, parser
from qmp_mouse import pointer
from run import check


def exercise(guest, mouse, open_app=False):
    catalog = Path(__file__).resolve().parents[2] / "libs/libmxecore/catalog.tsv"
    item, = (row.split("\t") for row in catalog.read_text().splitlines()
             if row.startswith("libreoffice\t\t"))
    name, version, url = item[2], item[4], item[9]
    guest.key("alt-r")
    guest.wait(rb"size=580x64")
    time.sleep(.4)
    guest.enter("app store")
    guest.wait(rb"PERM_NEEDED for '/Applications/App Store.app'")
    guest.allow()
    guest.wait(rb"first_present tid=\d+ win=\d+ size=964x")
    time.sleep(4)

    def click(x, y):
        mouse((x, y), "left-down", "left-up")
        time.sleep(1)

    click(125, 105)
    guest.text("libreoffice")
    time.sleep(2)
    guest.screenshot("results")
    click(350, 211)
    guest.screenshot("edition")
    click(896, 167)
    launch = rb"spawn: '/System/bin/mxe' -> T(\d+) "
    tid = re.search(launch, guest.wait(launch, 20))[1]
    time.sleep(2)
    guest.screenshot("approval")
    click(620, 505)
    guest.wait(re.escape(f"{name} {version} from {url}".encode()), 30)
    guest.screenshot("download")
    # The installer worker, not the Store window thread, parents MXE.
    end = rb"lxe exit: tid=" + tid + rb" parent=\d+ code=(-?\d+) "
    log = guest.wait(end, 900)
    time.sleep(2)
    guest.screenshot("result")
    status = int(re.search(end, log)[1])
    check(status == 0, f"MXE installation failed with exit code {status}")
    check(re.search(rb"MXE-PROGRESS 60 Checking the download.*MXE-PROGRESS 65 Unpacking"
                    rb".*Installed /Applications/LibreOffice\.app\r?\n", log, re.S),
          "missing verification, unpacking or installation record")
    print(f"PASS Store installed {name} {version} via MXE")

    if open_app:
        click(896, 167)
        guest.wait(rb"PERM_NEEDED for '/Applications/LibreOffice\.app'", 30)
        guest.screenshot("permission")
        guest.allow()
        guest.wait(rb"spawn: '/Applications/LibreOffice\.app' -> T\d+ ", 30)
        time.sleep(75)
        guest.screenshot("opened")
        print("PASS Store launched LibreOffice, inspect the opened screenshot")


if __name__ == "__main__":
    cli = parser()
    cli.description = __doc__
    cli.add_argument("--open-app", action="store_true", help="open LibreOffice and capture its first screen")
    args = cli.parse_args()
    if not args.image:
        cli.error("--image is required")
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory() as work:
        qmp = str(Path(work) / "qmp")
        with boot(args, args.image, fresh=True, online=True, qmp=qmp, standard_user=True) as guest:
            with pointer(guest, qmp) as mouse:
                exercise(guest, mouse, args.open_app)
