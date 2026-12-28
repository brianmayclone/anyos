#!/usr/bin/env python3
"""Check an original Google Chrome amd64 .deb under LXE in an isolated VM."""
import re
import shutil
import subprocess
import time
from pathlib import Path

from linux_gui import BLUE, HERE, LIGHT, RED, boot, check, parser, stage

# A visible marker distinguishes a rendered page from an empty X11 surface.
# Space must travel through the desktop, the X server and the JS event loop.
PROBE_HTML = f"""<!doctype html><meta charset=utf-8><title>anyOS LXE</title>
<style>
body {{margin:0; background:#f3f6fa; color:#172f44; font:16px Arial,sans-serif}}
main {{width:480px; margin:60px auto; text-align:center; background:white;
       padding:36px 0; border-radius:20px; border:1px solid #dfe7ef}}
h1 {{font-size:30px; margin:0 0 10px}}
p {{margin:0 0 24px; color:#577087}}
a {{display:block; width:298px; padding:14px; margin:22px auto 0; color:white;
    background:#173952; border-radius:10px; text-decoration:none}}
#marker, #control {{display:inline-block;width:160px;height:128px;border-radius:10px}}
#marker {{background:#{RED.hex()}}}
#control {{background:#{LIGHT.hex()}}}
</style>
<main><h1>anyOS LXE</h1><p>Mit der Leertaste die Farbe wechseln.</p>
<div id=marker></div> <div id=control></div>
<a href="demo.html">Projektzeiten öffnen</a></main>
<script>
addEventListener("keydown", event => {{
    if (event.key === " ") document.getElementById("marker").style.background = "#{BLUE.hex()}";
}});
</script>
"""


def check_browser(guest, offset):
    with guest.log.open("rb") as stream:
        stream.seek(offset)
        log = stream.read()
    failure = rb"EXCEPTION:|Thread Crash Report|User process fault|KERNEL PANIC|FATAL:|lxe gui: application failed|"
    check(not re.search(failure + guest.done, log), f"browser process failed, see {guest.log}")


def await_marker(guest, offset, name, color, *, control=True, webgl=False, virgl=False):
    frame = guest.log.with_suffix(".ppm")
    try:
        for _ in range(360):
            check_browser(guest, offset)
            guest.send(f'screendump "{frame}"')
            pixels = frame.read_bytes()
            if webgl and pixels.count(bytes.fromhex("a21230")) >= 4096:
                guest.screenshot("webgl-error")
                raise RuntimeError(f"WebGL reported a failure, see {guest.log}")
            if virgl and pixels.count(bytes.fromhex("19754d")) < 240:
                time.sleep(.25)
                continue
            # Allow for scaling and the dock obscuring some of the image.
            if pixels.count(color) >= 4096 and (not control or pixels.count(LIGHT) >= 4096):
                guest.screenshot(name)
                check_browser(guest, offset)
                return
            time.sleep(.25)
        guest.screenshot(name + "-failed")
        raise TimeoutError(f"{name} marker missing, see {guest.log}")
    finally:
        frame.unlink(missing_ok=True)


def verify_demo(guest, offset):
    # Follow the normal link in the current tab. The demo has no test hooks.
    guest.key("tab")
    guest.key("ret")
    await_marker(guest, offset, "chart", bytes.fromhex("2a63bd"), control=False)
    for key in "lxe":
        guest.key(key)
    filtered = bytes.fromhex("137760")
    await_marker(guest, offset, "filtered", filtered, control=False)
    guest.key("tab")  # Move focus out of the search input.
    for _ in range(4):
        guest.key("pgdn")
        time.sleep(.45)
    await_marker(guest, offset, "summary", bytes.fromhex("594487"), control=False)
    guest.key("home")
    await_marker(guest, offset, "top", filtered, control=False)
    print("PASS Chrome link navigation, text search, canvas redraw and scrolling")


def close_window(guest, tid):
    guest.key("ctrl-w")
    log = guest.wait(guest.done, 60)
    check(re.search(rb"lxe exit: tid=\d+ parent=" + tid + rb" code=0 ", log)
          and re.search(rb"lxe exit: tid=" + tid + rb" parent=\d+ code=0 ", log)
          and not re.search(rb"unsupported X11 request (10|25)\b|Thread Crash Report|EXCEPTION:|FATAL:", log),
          f"unclean Chrome or X11 exit, see {guest.log}")
    time.sleep(.8)


def verify_reopen(guest, tid):
    close_window(guest, tid)
    # Guest.enter only handles lower-case letters. Send the original case
    # of the profile name and the URL colon with German keyboard scan codes.
    def enter(command):
        keys = {" ": "spc", ".": "dot", "/": "shift-7", ":": "shift-dot",
                "-": "slash", "y": "z", "z": "y"}
        print(command, flush=True)
        for char in command:
            shift = "shift-" if char.isupper() else ""
            guest.key(shift + keys.get(char.lower(), char.lower()))
        guest.key("ret")

    enter("lxe run --user /usr/bin/test -s /home/lxe-0/.config/google-chrome/Default/History")
    log = guest.wait(guest.done, 45)
    check(b"[ERROR]" not in log and b"[FATAL]" not in log,
          f"missing Chrome History after exit, see {guest.log}")
    time.sleep(.8)
    start = guest.offset
    enter("lxe chrome file:///opt/blank.html")
    output = guest.wait(rb"spawn: '/System/bin/lxegui' -> T\d+ ", 30)
    tid = re.search(rb"-> T(\d+) $", output)[1]
    await_marker(guest, start, "reopened", RED)
    guest.key("spc")
    await_marker(guest, start, "reopened-input", BLUE)
    close_window(guest, tid)
    print("PASS Chrome closed, reused its LXE profile, handled input and closed again")


def setup(args):
    def prepare(root, opt):
        shutil.copyfile(args.chrome_deb, root / "chrome.deb")
        (opt / "blank.html").write_text(PROBE_HTML)
        shutil.copyfile(HERE / "chrome_demo.html", opt / "demo.html")
        shutil.copyfile(HERE / "chrome_webgl.html", opt / "webgl.html")
        if not args.installed:
            subprocess.run(["cc", "-static", "-O2", HERE / "chrome_probe.c", "-o", opt / "launch"],
                           check=True)

    disk = stage(args, prepare)
    with boot(args, disk, install=True) as guest:
        guest.bootstrap()
        for dependencies in [
                "libgtk-3-0 libnss3 libgbm1 libasound2 libvulkan1 libxkbcommon0 libgl1 libglx-mesa0 fontconfig "
                "libxcomposite1 libxdamage1 libxfixes3 libxrandr2 libudev1",
                "fonts-liberation ca-certificates libcups2 libatk-bridge2.0-0 "
                "libatspi2.0-0 libcurl4 libdbus-1-3 libexpat1 libnspr4 libpango-1.0-0 wget xdg-utils"]:
            guest.command("lxe apt install -y " + dependencies, 1200)
        guest.command("lxe ldconfig")
        guest.command("lxe run /usr/bin/fc-cache", 300)
        log = guest.command("lxe pkg install /chrome.deb", 600)
        check(b"installed 'google-chrome-stable'" in log, "incomplete Chrome installation")
        guest.screenshot("installed")
    return disk


def main():
    cli = parser()
    cli.description = __doc__
    cli.add_argument("--chrome-deb", type=Path, help="local original amd64 .deb, never launched on host")
    cli.add_argument("--version-only", action="store_true")
    cli.add_argument("--installed", action="store_true",
                     help="use lxe chrome and lxe run --user without the test launcher")
    cli.add_argument("--virgl", action="store_true", help="request lxe chrome --virgl in a configured guest")
    cli.add_argument("--reopen", action="store_true", help="close and reopen the installed browser with a file URL")
    cli.add_argument("--software", action="store_true", help="explicitly request CPU rendering")
    cli.add_argument("--demo", action="store_true", help="follow the local link and exercise the dashboard")
    cli.add_argument("--webgl", action="store_true", help="run a separate WebGL context and readback check")
    cli.add_argument("--namespace-test", action="store_true",
                     help="run a separate Linux namespace test before Chrome")
    cli.add_argument("--repeat", type=int, default=1,
                     help="run --version this many times in the same VM before trying the GUI")
    args = cli.parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    if not args.image and not args.chrome_deb:
        cli.error("Supply --chrome-deb or an already prepared --image")
    if args.version_only and (args.demo or args.software):
        cli.error("--demo and --software require a GUI run")
    if args.webgl and (args.demo or args.software or args.version_only):
        cli.error("--webgl requires a separate GUI run")
    if args.installed and args.software:
        cli.error("--software requires the test launcher")
    if args.virgl and (not args.installed or args.version_only):
        cli.error("--virgl requires --installed and a GUI run")
    if args.reopen and (not args.installed or args.version_only or args.virgl or args.webgl):
        cli.error("--reopen requires a standard --installed GUI run")
    if args.repeat < 1:
        cli.error("--repeat must be positive")
    disk = args.image or setup(args)
    with boot(args, disk) as guest:
        if args.namespace_test:
            log = guest.command("lxe run /opt/testns", 45)
            check(b"NAMESPACE PASS" in log and b"Thread Crash Report" not in log,
                  f"credential test failed, see {guest.log}")
            print("PASS Linux user namespace and credential tests", flush=True)
        if args.installed:
            identity = guest.command("lxe run --user /usr/bin/id", 45)
            check(re.search(rb"uid=1000\b.*gid=1000\b.*groups=1000\b", identity),
                  f"unexpected LXE user identity, see {guest.log}")
            print("PASS LXE unprivileged user", flush=True)
            launcher = b"usr/local/bin/lxe-user"
            command = "lxe run --user /opt/google/chrome/chrome --version"
        else:
            launcher = b"opt/launch"
            command = "lxe run /opt/launch --version"
        for i in range(args.repeat):
            log = guest.command(command, 120)
            version = re.search(rb"Google Chrome [0-9.]+", log)
            launch = re.search(rb"spawn: '/System/var/lxe/rootfs/" + launcher + rb"' -> T(\d+) ", log)
            check(version and (args.installed or b"Launching Chrome as uid=1000 gid=1000" in log)
                  and b"EXCEPTION:" not in log and launch
                  and re.search(rb"lxe exit: tid=" + launch[1] + rb" parent=\d+ code=0 ", log),
                  f"Chrome version check {i + 1} failed, see {guest.log}")
            print(f"{i + 1}/{args.repeat}", version[0].decode(), flush=True)
        guest.screenshot("version")
        if args.version_only:
            return

        start = guest.offset
        option = " --webgl" if args.webgl else " --software" if args.software else ""
        if args.installed:
            page = "/opt/webgl.html" if args.webgl else "/opt/blank.html"
            command = "lxe chrome " + ("--virgl " if args.virgl else "") + page
        else:
            command = "lxe gui /opt/launch" + option
        print(command, flush=True)
        guest.enter(command)
        output = guest.wait(rb"spawn: '/System/bin/lxegui' -> T\d+ ", 30)
        tid = re.search(rb"-> T(\d+) $", output)[1]
        # Hidden toolkit windows (typically 1 x 1) do not count as a browser.
        presented = rb"first_present tid=" + tid + rb" win=\d+ size=[1-9]\d{2,}x[1-9]\d{2,}"
        # Do not terminate the VM on an auxiliary process fault. Capture
        # subsequent browser diagnostics, but never count that run as clean.
        log = guest.wait(presented + rb"|FATAL:[^\r\n]+|" + guest.done, 120)
        guest.screenshot("startup")
        if args.software:
            check(b"Requesting Chrome software rendering" in log, "restage the launcher for --software")
        if args.webgl and not args.installed:
            check(b"Requesting Chrome WebGL probe" in log, "restage the launcher for --webgl")
        check(re.search(presented, log), f"Chrome failed before first presentation, see {guest.log}")
        if args.webgl:
            await_marker(guest, start, "webgl-red", RED, webgl=True, virgl=args.virgl)
            guest.key("spc")
            await_marker(guest, start, "webgl-blue", BLUE, webgl=True, virgl=args.virgl)
            close_window(guest, tid)
            print("PASS Chrome", "WebGL 2 VirGL" if args.virgl else "WebGL",
                  "shaders, readbacks, red and blue desktop frames and clean exit")
            return
        await_marker(guest, start, "page", RED)
        guest.key("spc")
        await_marker(guest, start, "input", BLUE)
        print("PASS Chrome rendered the LXE test page and handled keyboard input", flush=True)
        if args.demo:
            verify_demo(guest, start)
        if args.reopen:
            verify_reopen(guest, tid)


if __name__ == "__main__":
    main()
