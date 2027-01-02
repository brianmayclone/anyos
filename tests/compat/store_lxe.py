#!/usr/bin/env python3
"""Check on-demand setup, approval, details and Store activation on a fresh image.

Requires the stock 1024x768 English desktop, German keymap, UID 1000, the
image's passwordless test administrator and access to Debian mirrors.
The local-cancel and chrome-cancel variants need Pillow, dpkg-deb and a clean shared base with empty Downloads.
They run offline unless --install-dependencies is set.
The code variant also needs Microsoft's download service and a 6 GiB disk.
The claude-code variant needs Anthropic's, and checks a program in the Terminal
that starts with the private home folder of an account without one.
The calc, xboard, gimp, mousepad, teams-web and godot variants require a preloaded LXE base with Pillow on the host.
The podman and docker variants install from search and check the client version.
The offline variant loses the network while LXE is set up.
The icon-retry, android-retry and debian-retry variants need Pillow and an empty personal Store cache.
For debian-retry use an image without preloaded AppStream icons.
The claude-progress variant verifies the LXE setup UI and Dock, stopping
before app installation. The XZoom check covers opening a window. It does not check magnification.
"""
import argparse
import re
from pathlib import Path
import tempfile
import time

from linux_gui import boot
from qmp_mouse import pointer
from run import check
from store_icons import installed_icons


# Programs found by their name, with the Debian package that has them.
CLIENTS = {"podman": b"podman", "docker": b"docker.io"}
SEARCHED = {**CLIENTS, "gimp": b"gimp", "godot": b"godot3", "mousepad": b"mousepad"}
LOCAL_QUERIES = {"local-cancel": "minecraft", "chrome-cancel": "google chrome"}
ICON_QUERIES = {"icon-retry": "microsoft teams", "debian-retry": "mousepad", "android-retry": "wechange"}
DETAIL_ACTION = (896, 167)


def check_no_store_alert(log, store_tid):
    # Alert width depends on the message. Ignore windows of other processes.
    check(b"first_present tid=" + store_tid + b" win=" not in log,
          "unexpected Store window after declining approval")


def cancel_removal(guest, click, store_tid, *, expire=False):
    """Decline removal or leave the request unanswered until it expires."""
    start = guest.log.stat().st_size
    click(760, 443)
    launch = rb"spawn: '/System/bin/lxe' -> T(\d+) "
    spawned = rb"\[(\d+)\] " + launch
    begin, tid = re.search(spawned, guest.wait(spawned, 15)).groups()
    time.sleep(3)
    guest.screenshot("remove-pending" if expire else "remove-request")
    if not expire:
        guest.key("esc")
    guest.wait(rb"\[ERROR\]\s+Administrator approval", 140 if expire else 15)
    exited = rb"\[(\d+)\] lxe exit: tid=" + tid + rb" parent=\d+ code=77 "
    end = re.search(exited, guest.wait(exited, 10))[1]
    if expire:
        elapsed = int(end) - int(begin)
        check(elapsed >= 90000, f"approval stopped early after {elapsed} guest ms")
        print(f"PASS unanswered Linux removal expired after {elapsed} guest ms", flush=True)
    time.sleep(2)
    guest.screenshot("remove-expired" if expire else "remove-denied")
    log = guest.log.read_bytes()[start:]
    check(re.findall(launch, log) == [tid], "unexpected LXE launch while removing")
    check_no_store_alert(log, store_tid)


def prepare_local_file(guest):
    # Longer than the old 230-byte limit with the Downloads path.
    name = "local file " + "x" * 205
    guest.enter(f'cp /probe.deb "$HOME/Downloads/{name}.deb"')
    guest.wait(rb"/Downloads/" + re.escape(name.encode()) + rb"\.deb size=[1-9]\d* entry_dirty=true durable=true", 15)


def local_setup(guest, click, query, install_dependencies, *, mismatch=False):
    """Use the file picker. Only the generated mismatch fixture may be approved."""
    check(not mismatch or install_dependencies, "mismatch requires the local file step")
    log = guest.log.read_bytes()
    start = len(log)
    store = re.findall(rb"spawn: '/Applications/App Store.app' -> T(\d+) ", log)[-1]
    new_window = rb"first_present tid=" + store + rb" win="
    click(125, 105)
    guest.text(query)
    # First-run catalog and icon downloads can redraw the results.
    time.sleep(5 if install_dependencies else 1)
    guest.screenshot("results")
    click(350, 211)
    time.sleep(1)
    guest.screenshot("details")
    click(*DETAIL_ACTION)
    guest.wait(rb"first_present tid=\d+ win=\d+ size=784x494", 15)
    click(190, 399)  # Downloads
    click(427, 254)  # The only file
    guest.screenshot("selected")
    guest.key("ret")
    launch = rb"spawn: '/System/bin/lxe' -> T(\d+) "
    tid = re.search(launch, guest.wait(launch, 20))[1]
    time.sleep(3)
    guest.screenshot("request")
    if install_dependencies:
        click(620, 515)
        end = rb"lxe exit: tid=" + tid + rb" parent=\d+ code=(\d+) "
        result = guest.wait(end, 900)
        check(re.search(end, result)[1] == b"0", "dependency installation failed")
        _, step, packages = result.partition(b"LXE-PROGRESS next 0 0")
        check(step, "expected first-time LXE setup")
        # A dependency beyond the old command length limit in each list.
        tail = b"xdg-utils" if query == "google chrome" else b"mesa-vulkan-drivers"
        check(b"Setting up " + tail + b" " in packages, "missing final dependency")
        tid = re.search(launch, guest.wait(launch, 20))[1]
        time.sleep(2)
        guest.screenshot("local")
    outcome_start = guest.log.stat().st_size
    if mismatch:
        click(620, 515)
        result = guest.wait(rb"lxe exit: tid=" + tid + rb" parent=\d+ code=1 ", 60)
        check(b"lxe pkg: package name does not match" in result, "unexpected local failure")
        check(not re.search(rb"(?:Unpacking|Setting up) (?:xzoom|setup-probe) ", result),
              "unexpected installation before the name check")
        check(b"lxe pkg: installed " not in result, "local package installed despite mismatch")
    else:
        guest.key("esc")
        guest.wait(rb"\[ERROR\]\s+Administrator approval", 15)
        guest.wait(rb"lxe exit: tid=" + tid + rb" parent=\d+ code=77 ", 10)
    if mismatch:
        guest.wait(new_window, 10)
    else:
        time.sleep(2)
    outcome_image = "mismatch" if mismatch else "denied"
    guest.screenshot(outcome_image)
    from PIL import Image

    def action(name):
        x, y = DETAIL_ACTION
        with Image.open(guest.log.with_name(f"{guest.log.stem}-{name}.png")) as image:
            return image.crop((x - 60, y - 14, x + 60, y + 14)).convert("RGB").tobytes()

    check(action("details") == action(outcome_image), "file picker action still busy")
    if mismatch:
        guest.key("ret")
        time.sleep(1)
    else:
        check(new_window not in guest.log.read_bytes()[outcome_start:], "unexpected alert after cancellation")
    click(*DETAIL_ACTION)
    guest.wait(rb"first_present tid=\d+ win=\d+ size=784x494", 10)
    guest.screenshot("retry")
    guest.key("esc")
    expected = 2 if install_dependencies else 1
    log = guest.log.read_bytes()[start:]
    check(len(re.findall(launch, log)) == expected, "unexpected LXE invocation count")
    if not mismatch:
        check(b"lxe pkg: installed " not in log, "local package installed despite cancellation")
    outcome = "mismatched file rejected" if mismatch else "cancelled"
    print(f"PASS {query} {outcome} after {expected} LXE invocation(s), file picker reopened")


def icon_retry(guest, click, mouse, variant):
    """Reconnect without changing the open result or clicking Refresh."""
    from PIL import Image

    # The yellow Mousepad pencil comes from AppStream, the blue Teams
    # symbol from the vendor. WECHANGE has only a German F-Droid icon.
    query = ICON_QUERIES[variant]
    if variant == "android-retry":
        catalog = Path(__file__).resolve().parents[2] / "apps/store/android-icons.tsv"
        rows = [line.split("\t") for line in catalog.read_text().splitlines()
                if line.startswith("com.kolloware.wechange\t")]
        check(len(rows) == 1 and "/de-DE/" in rows[0][1], "expected only a German icon")

    def pencil_pixels(data):
        return sum(r > 190 and g > 155 and b < 110 for r, g, b in data)

    def capture(name):
        guest.screenshot(name)
        with Image.open(guest.log.with_name(f"{guest.log.stem}-{name}.png")) as image:
            if variant == "debian-retry":
                # The top edge of the keyboard outline is above the title.
                row = image.convert("RGB")
                blue = sum(row.getpixel((x, 177))[2] > row.getpixel((x, 177))[0] + 90
                           for x in range(310, 470))
                check(blue > 150, f"missing result focus in {name}")
            icon = image.crop((248, 186, 296, 234)).convert("RGB")
            title = image.crop((305, 184, 485, 229)).convert("RGB")
            data = icon.get_flattened_data() if hasattr(icon, "get_flattened_data") else icon.getdata()
            if variant == "android-retry":
                # Dark violet WE lettering on a white square.
                colored = sum(b > r + 15 and r > g + 5 and b < 150 for r, g, b in data)
                if colored > 150:
                    check(sum(min(rgb) > 245 for rgb in data) > 1200, "missing white icon background")
            elif variant == "debian-retry":
                colored = pencil_pixels(data)
            else:
                colored = sum(b > r + 40 and b > g + 25 for r, g, b in data)
            return title.tobytes(), colored

    click(125, 105)
    guest.text(query)
    mouse((944, 660))
    time.sleep(5)
    if variant == "debian-retry":
        guest.key("shift-tab")
        time.sleep(.5)
    title, colored = capture("disconnected")
    check(colored < 10, "expected the neutral package before reconnecting")
    guest.send("set_link n0 on")
    deadline = time.monotonic() + 90
    while time.monotonic() < deadline:
        time.sleep(3)
        current, colored = capture("reconnected")
        check(current == title, "search result changed during icon retry")
        if colored > 150:
            if variant == "debian-retry":
                # A painted focus outline alone does not prove that the row
                # still receives Enter. Check the larger icon on the detail page.
                offset = guest.log.stat().st_size
                guest.key("ret")
                guest.screenshot("keyboard-detail")
                path = guest.log.with_name(f"{guest.log.stem}-keyboard-detail.png")
                with Image.open(path) as image:
                    icon = image.crop((243, 115, 347, 219)).convert("RGB")
                    data = icon.get_flattened_data() if hasattr(icon, "get_flattened_data") else icon.getdata()
                    check(pencil_pixels(data) > 600, "Enter did not open Mousepad details")
                with guest.log.open("rb") as log:
                    log.seek(offset)
                    check(b"spawn: '/System/bin/lxe'" not in log.read(), "Enter started LXE")
            print(f"PASS {query} icon appeared in the same row after reconnecting")
            return
    raise TimeoutError(f"{query} icon did not appear after reconnecting")


def wait_for_code(guest):
    # Electron presents an empty light window before the workbench paints.
    # Require the pinned editor's dark background on the stock desktop.
    frame = guest.log.with_suffix(".ppm")
    try:
        for _ in range(120):
            guest.send(f'screendump "{frame}"')
            if frame.read_bytes().count(bytes((18, 19, 20))) > 250_000:
                time.sleep(4)
                guest.screenshot("launched")
                return
            time.sleep(1)
        guest.screenshot("blank-editor")
        raise TimeoutError("VS Code did not paint its workbench")
    finally:
        frame.unlink(missing_ok=True)


def check_bootstrap(guest, click):
    # The stock theme draws a blue progress bar at the bottom of Store.
    # Require pixels in the actual bar, independent of the status text.
    frame = guest.log.with_name("bootstrap.ppm")
    try:
        for _ in range(24):
            guest.send(f'screendump "{frame}"')
            header, _, pixels = frame.read_bytes().partition(b"\n255\n")
            check(b"1024 768" in header, "unexpected display dimensions")
            if pixels[676 * 3072:686 * 3072].count(bytes((0, 122, 255))) >= 16:
                break
            time.sleep(.2)
        else:
            guest.screenshot("no-progress")
            raise TimeoutError("no visible LXE progress bar")
    finally:
        frame.unlink(missing_ok=True)
    guest.screenshot("progress")
    click(542, 726)  # Terminal on the stock Dock
    started = guest.wait(rb"spawn: '/Applications/Terminal.app' -> T(\d+) ", 8)
    tid = re.search(rb"-> T(\d+) $", started)[1]
    guest.wait(rb"first_present tid=" + tid + rb" win=\d+ size=640x400", 8)
    # A stalled Dock could deliver the click only after the setup finished.
    guest.wait(rb"LXE-PROGRESS (?:fetch|unpack|install) ", 15)
    guest.screenshot("terminal")
    print("PASS visible LXE bootstrap and responsive Dock during installation")


def wait_for_reply(guest):
    """Check e2-e4 and a black piece moving out of the first two ranks."""
    from PIL import Image

    def pieces(image, col, row, white=False):
        x, y = 336 + 50 * col, 282 + 50 * row
        pixels = image.crop((x - 19, y - 19, x + 19, y + 19))
        data = pixels.get_flattened_data() if hasattr(pixels, "get_flattened_data") else pixels.getdata()
        if white:
            return sum(r > 240 and g > 240 and b > 175 for r, g, b in data)
        return sum(max(rgb) < 60 for rgb in data)

    frame = guest.log.with_suffix(".ppm")
    try:
        # Fairy-Max chooses a move based on its clock, not a fixed depth.
        for _ in range(60):
            time.sleep(1)
            guest.send(f'screendump "{frame}"')
            with Image.open(frame) as image:
                if pieces(image, 4, 6, True) > 100 or pieces(image, 4, 4, True) < 300:
                    continue
                vacated = any(pieces(image, col, row) < 100
                              for col in range(8) for row in (0, 1))
                moved = any(pieces(image, col, row) > 350
                            for col in range(8) for row in (2, 3))
                if vacated and moved:
                    guest.screenshot("reply")
                    print("PASS Store XBoard e2-e4 and Fairy-Max reply")
                    return
        raise TimeoutError("XBoard did not display e2-e4 and a Fairy-Max reply")
    finally:
        frame.unlink(missing_ok=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("image", type=Path)
    parser.add_argument("--package", choices=("xzoom", "code", "claude-code", "calc", "xboard", "claude-progress", "offline", "teams-web", *LOCAL_QUERIES, *ICON_QUERIES, *SEARCHED), default="xzoom",
                        help="Use code for the Discover vendor install on a fresh 6 GiB image")
    parser.add_argument("--install-dependencies", action="store_true",
                        help="Set up LXE and dependencies online before declining the local package")
    parser.add_argument("--file", action="append", default=[], metavar="SOURCE=TARGET",
                        help="Inject a candidate file into the temporary local-cancel or chrome-cancel overlay")
    parser.add_argument("--qemu", default="qemu-system-x86_64")
    parser.add_argument("--ovmf", default="/usr/share/qemu/OVMF.fd")
    parser.add_argument("--nvme", action="store_true", help="use an NVMe disk, as most PCs have, instead of SATA")
    parser.add_argument("--output", type=Path)
    args = parser.parse_args()
    if args.file and args.package not in LOCAL_QUERIES:
        parser.error("--file requires local-cancel or chrome-cancel")
    if args.install_dependencies and args.package not in LOCAL_QUERIES:
        parser.error("--install-dependencies requires local-cancel or chrome-cancel")
    if args.output is None:
        args.output = Path(tempfile.mkdtemp(prefix="store-lxe-", dir="build"))
    else:
        args.output.mkdir(parents=True)
    print("Output", args.output, flush=True)
    with tempfile.TemporaryDirectory() as work:
        qmp = str(Path(work) / "qmp")
        local = args.package in LOCAL_QUERIES
        disk = args.image
        if local:
            from common_base import DISK, overlay
            from lxe_local_setup import fixture

            base = args.image.resolve(strict=True)
            if base.name != DISK:
                parser.error("local cancellation tests require the published clean base image")
            disk = Path(work) / "local.qcow2"
            files = [(fixture(Path(work)), "/probe.deb")]
            for item in args.file:
                source, sep, target = item.partition("=")
                if not sep or not target.startswith("/"):
                    parser.error("expected --file SOURCE=/absolute/target")
                files.append((Path(source).resolve(strict=True), target))
            overlay(base.parent, disk, files)
            args.adjust_qemu = lambda cmd: cmd + ["-device", "qemu-xhci", "-device", "usb-tablet"]
        with boot(args, disk, fresh=True, online=not local or args.install_dependencies, qmp=qmp, standard_user=True) as guest:
            with pointer(guest, qmp) as mouse:
                def click(x, y):
                    mouse((x, y), "left-down", "left-up")
                    time.sleep(.5)

                def install(*, retry=False):
                    if not retry:
                        click(*action)
                        if args.package in ("calc", "godot"):
                            # The tested Mac (Calc) or Android (Godot) edition
                            # precedes Linux. With only Linux the same point
                            # falls on the non-interactive Information list.
                            time.sleep(1)
                            click(800, 447)
                            guest.screenshot("linux-edition")
                    for last in (False, False, True):
                        # The page of the app may open late on a busy host.
                        click(*DETAIL_ACTION)
                        try:
                            started = guest.wait(rb"spawn: '/System/bin/lxe' -> T(\d+) ", 20 if last else 8)
                            break
                        except TimeoutError:
                            if last:
                                guest.screenshot("no-install")
                                raise
                    time.sleep(1)
                    return re.search(rb"-> T(\d+) $", started)[1]

                check(b"lxemanager: ui ready" not in guest.log.read_bytes(), "automatic prompt")
                if local:
                    guest.open_terminal()
                    prepare_local_file(guest)
                if args.package in ICON_QUERIES:
                    guest.send("set_link n0 off")
                guest.key("alt-r")
                guest.wait(rb"\bsize=580x64\b")
                time.sleep(.3)
                guest.enter("app store")
                guest.wait(rb"PERM_NEEDED for '/Applications/App Store.app'")
                guest.wait(rb"first_present tid=\d+ win=\d+ size=400x\d+")
                guest.allow()
                window = rb"first_present tid=(\d+) win=\d+ size=964x\d+"
                store_tid = re.search(window, guest.wait(window))[1]
                time.sleep(1)
                if local:
                    local_setup(guest, click, LOCAL_QUERIES[args.package], args.install_dependencies)
                    return
                if args.package in ICON_QUERIES:
                    icon_retry(guest, click, mouse, args.package)
                    return
                if args.package == "teams-web":
                    action = (552, 209)
                    click(125, 105)
                    guest.text("microsoft teams")
                    time.sleep(5)
                    guest.screenshot("find")
                    installer = install()
                    guest.screenshot("package-approval")
                    click(620, 505)
                    output = guest.wait(rb"lxe exit: tid=" + installer + rb" parent=\d+ code=0 ", 900)
                    check(b"lxe: Teams web shortcut ready in Firefox ESR" in output,
                          "missing Teams web shortcut")
                    check(b"the icon of teams-web is not available" not in output,
                          "Teams icon download failed")
                    time.sleep(4)
                    guest.screenshot("installed")
                    installed_icons(guest, click, mouse, "microsoft teams")
                    return
                if args.package == "xboard":
                    action = (552, 209)
                    click(125, 105)
                    for key in "xboard":
                        guest.key(key)
                    time.sleep(1)
                    guest.screenshot("find")
                    install()
                    guest.screenshot("package-approval")
                    click(620, 505)
                    guest.wait(rb"Setting up fairymax ", 600)
                    guest.wait(rb"lxe: installed /Applications/Xboard.app", 120)
                    time.sleep(3)
                    guest.screenshot("installed")
                    click(*DETAIL_ACTION)
                    guest.wait(rb"PERM_NEEDED for '/Applications/[Xx][Bb]oard.app'")
                    time.sleep(.8)
                    guest.allow()
                    guest.wait(rb"execve: .*linux='/usr/games/xboard'")
                    guest.wait(rb"execve: .*linux='/usr/games/fairymax'")
                    time.sleep(5)
                    guest.screenshot("opening")
                    mouse((535, 583), "left-down", (535, 483), "left-up")
                    mouse((750, 430))
                    wait_for_reply(guest)
                    return
                if args.package == "calc":
                    action = (552, 209)
                    click(125, 105)
                    for key in "libreoffice calc":
                        guest.key("spc" if key == " " else key)
                    time.sleep(1)
                    guest.screenshot("find")
                    install()
                    guest.screenshot("package-approval")
                    click(620, 505)
                    guest.wait(rb"lxe libreoffice: ready", 900)
                    time.sleep(3)
                    guest.screenshot("installed")
                    from libreoffice import store_calc
                    store_calc(guest, click)
                    return
                if args.package in SEARCHED:
                    package = SEARCHED[args.package]
                    action = (552, 209)
                    click(125, 105)
                    guest.text(args.package if args.package in CLIENTS else package.decode())
                    time.sleep(5 if args.package == "mousepad" else 1)
                    guest.screenshot("find")
                    installer = install()
                    guest.screenshot("package-approval")
                    click(620, 505)
                    if args.package in CLIENTS:
                        end = rb"lxe exit: tid=" + installer + rb" parent=\d+ code=(-?\d+) "
                        log = guest.wait(end, 1200)
                        time.sleep(4)
                        guest.screenshot("installed")
                        check(re.search(end, log)[1] == b"0", "package installation failed")
                        check(b"Setting up " + package + b" " in log, "missing client package")
                        guest.open_terminal()
                        client = args.package
                        output = guest.command(f"lxe run /usr/bin/{client} --version")
                        guest.screenshot("version")
                        check(re.search(client.encode() + rb" version [0-9]", output, re.I),
                              "missing client version")
                        print(f"PASS Store installed {package.decode()} and {client} reported its version")
                        return
                    guest.wait(rb"Setting up " + package + rb" ", 900)
                    if args.package == "mousepad":
                        # Both launchers belong to this package. The settings
                        # helper may be published before the editor.
                        output = guest.wait(rb"lxe exit: tid=" + installer + rb" parent=\d+ code=0 ", 300)
                        name = b"/Applications/Mousepad.app"
                        for path in (name, b"/Applications/Text Editor Settings.app"):
                            check(b"lxe: installed " + path in output, "missing " + path.decode())
                    else:
                        found = guest.wait(rb"lxe: installed /Applications/[^\r\n]+\.app", 300)
                        name = re.search(rb"installed (/Applications/[^\r\n]+\.app)$", found)[1]
                    print("Installed", name.decode(errors="replace"), flush=True)
                    time.sleep(5)
                    guest.screenshot("installed")
                    click(*DETAIL_ACTION)
                    guest.wait(rb"PERM_NEEDED for '" + re.escape(name) + rb"'")
                    # The question may open seconds later on a busy host.
                    guest.wait(rb"first_present tid=\d+ win=\d+ size=400x\d+", 60)
                    time.sleep(.8)
                    guest.allow()
                    guest.wait(rb"execve: .*linux='/usr/bin/" + package, 120)
                    guest.wait(rb"first_present tid=\d+ win=\d+ size=", 120)
                    for shot in range(3):
                        time.sleep(15)
                        guest.screenshot(f"launched-{shot}")
                    if args.package == "mousepad":
                        guest.key("ctrl-q")
                        time.sleep(2)
                        installed_icons(guest, click, mouse, "mousepad")
                    return
                if args.package == "claude-progress":
                    action = (552, 209)
                    click(125, 105)
                    for key in "claude":
                        guest.key(key)
                    time.sleep(1)
                    guest.screenshot("results")
                elif args.package == "claude-code":
                    action = (552, 209)
                    click(125, 105)
                    for key in "claude code":
                        guest.key("spc" if key == " " else key)
                    time.sleep(1)
                    guest.screenshot("results")
                elif args.package == "code":
                    action = (552, 428)  # Discover, first editor's pick
                    guest.screenshot("discover")
                else:
                    action = (552, 209)
                    click(125, 105)
                    for key in ("x", "y", "o", "o", "m"):
                        guest.key(key)
                    time.sleep(.7)
                    denied = install()
                    before_decline = guest.log.stat().st_size
                    time.sleep(3)
                    guest.key("esc")
                    guest.wait(rb"\[ERROR\]\s+Administrator approval")
                    guest.wait(rb"lxe exit: tid=" + denied + rb" parent=\d+ code=77 ", 10)
                    time.sleep(1)
                    guest.screenshot("denied")
                    check(b"linux base ready" not in guest.log.read_bytes(), "LXE set up without approval")
                retry = args.package in ("xzoom", "offline")
                installer = install(retry=retry)
                if retry:
                    log = guest.log.read_bytes()
                    check(re.findall(rb"spawn: '/System/bin/lxe' -> T(\d+) ", log) == [denied, installer],
                          "expected one cancelled request and one retry")
                    check_no_store_alert(log[before_decline:], store_tid)
                guest.screenshot("runtime-approval")
                click(620, 505)
                guest.wait(rb"LXE-PROGRESS fetch ", 180)
                if args.package == "offline":
                    guest.send("set_link n0 off")
                    # LXE keeps trying until the approval ends after ten minutes.
                    guest.wait(rb"cannot create a folder for downloads", 900)
                    guest.send("set_link n0 on")
                    guest.wait(rb"lxe exit: tid=" + installer + rb" parent=\d+ code=1 ", 300)
                    time.sleep(2)
                    guest.screenshot("offline")
                    log = guest.log.read_bytes()
                    check(b"PROGRESS next" not in log and b"Setting up xzoom" not in log, "went on without LXE")
                    guest.key("ret")
                    time.sleep(8)
                    install(retry=True)
                    guest.screenshot("asks-again")
                    click(620, 505)
                    guest.wait(rb"LXE-PROGRESS next 0 0", 900)
                    guest.wait(rb"Setting up xzoom ", 300)
                    print("PASS setting up fails without a network, the next attempt asks and works")
                    return
                if args.package == "claude-progress":
                    check_bootstrap(guest, click)
                    return
                guest.screenshot("progress")
                for name in ("details", "reopened"):
                    click(919, 659)
                    guest.wait(rb"first_present tid=.*size=640x420")
                    guest.screenshot(name)
                    click(766, 593)
                guest.wait(rb"LXE-PROGRESS finish 0 0", 900)
                # Nobody answers a second question from here on.
                guest.wait(rb"LXE-PROGRESS next 0 0", 180)
                time.sleep(3)
                guest.screenshot("one-approval")
                if args.package in ("code", "claude-code"):
                    package = args.package.encode()
                    guest.wait(rb"lxe: verified SHA-256 for " + package, 900)
                    result = guest.wait(rb"lxe: desktop package " + package + rb" [^ ]+ ready|"
                                        rb"\[ERROR\]\s+lxe desktop-install:", 1200)
                    check(b"lxe: desktop package " + package in result, args.package + " install failed")
                else:
                    guest.wait(rb"Setting up xzoom ", 300)
                guest.wait(rb"lxe exit: tid=" + installer + rb" parent=\d+ code=0 ", 180)
                time.sleep(2)
                guest.screenshot("installed")
                if args.package == "xzoom":
                    cancel_removal(guest, click, store_tid)
                click(*DETAIL_ACTION)
                if args.package == "claude-code":
                    guest.wait(rb"PERM_NEEDED for '/Applications/Claude Code.app'")
                    time.sleep(.8)
                    guest.allow()
                    started = guest.wait(rb"execve: .*linux='/usr/bin/claude'|home directory unavailable", 60)
                    check(b"unavailable" not in started, "no private home folder")
                    time.sleep(20)
                    guest.screenshot("launched")
                    guest.open_terminal()
                    guest.command("lxe run --user /usr/bin/test -O /home/lxe-1000")
                    guest.command("lxe run --user /usr/bin/test -w /home", expected_status=1)
                    return
                if args.package == "code":
                    guest.wait(rb"PERM_NEEDED for '/Applications/Visual Studio Code.app'")
                    time.sleep(.8)
                    guest.allow()
                    guest.wait(rb"execve: .*linux='/usr/share/code/code'", 180)
                    guest.wait(rb"first_present tid=\d+ win=\d+ size=1024x669", 180)
                    wait_for_code(guest)
                    return
                guest.wait(rb"PERM_NEEDED for '/Applications/Screen Magnifier.app'")
                time.sleep(.8)
                guest.allow()
                guest.wait(rb"execve: .*linux='/usr/bin/xzoom'")
                guest.wait(rb"first_present tid=.*size=320x240")
                guest.screenshot("launched")
                print("PASS one approval for LXE and the program", flush=True)
                # Setting up needs the environment for itself.
                program = re.findall(rb"execve: tid=(\d+) linux='/usr/bin/xzoom'", guest.log.read_bytes())[-1]
                guest.open_terminal()
                guest.command("kill " + program.decode())
                time.sleep(3)

                def refused(name):
                    guest.enter("lxe --progress apt install -y sl")
                    time.sleep(3)
                    guest.screenshot(name)
                    guest.key("esc")
                    guest.wait(rb"\[ERROR\] Administrator approval", 10)
                    guest.wait(rb"lxe exit: tid=\d+ parent=\d+ code=77 ", 10)
                    print("PASS", name, flush=True)

                refused("the next package asks again")
                guest.enter("lxe --progress setup")
                time.sleep(3)
                guest.screenshot("setup-alone")
                click(620, 505)
                guest.wait(rb"linux base ready", 30)
                guest.wait(rb"lxe exit: tid=\d+ parent=\d+ code=0 ", 600)
                time.sleep(2)
                refused("setting up alone does not cover packages")


if __name__ == "__main__":
    main()
