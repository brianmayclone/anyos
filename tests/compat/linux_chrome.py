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


def await_marker(guest, offset, name, color, *, control=True, webgl=False):
    frame = guest.log.with_suffix(".ppm")
    try:
        for _ in range(360):
            check_browser(guest, offset)
            guest.send(f'screendump "{frame}"')
            pixels = frame.read_bytes()
            if webgl and pixels.count(bytes.fromhex("a21230")) >= 4096:
                guest.screenshot("webgl-error")
                raise RuntimeError(f"WebGL reported a failure, see {guest.log}")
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


def setup(args):
    def prepare(root, opt):
        shutil.copyfile(args.chrome_deb, root / "chrome.deb")
        (opt / "blank.html").write_text(PROBE_HTML)
        shutil.copyfile(HERE / "chrome_demo.html", opt / "demo.html")
        shutil.copyfile(HERE / "chrome_webgl.html", opt / "webgl.html")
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
        check(b"installed '/chrome.deb'" in log, "incomplete Chrome installation")
        guest.screenshot("installed")
    return disk


def main():
    cli = parser()
    cli.description = __doc__
    cli.add_argument("--chrome-deb", type=Path, help="local original amd64 .deb, never launched on host")
    cli.add_argument("--version-only", action="store_true")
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
        cli.error("--webgl requires a separate run with the default graphics backend")
    if args.repeat < 1:
        cli.error("--repeat must be positive")
    disk = args.image or setup(args)
    with boot(args, disk) as guest:
        if args.namespace_test:
            log = guest.command("lxe run /opt/testns", 45)
            check(b"NAMESPACE PASS" in log and b"Thread Crash Report" not in log,
                  f"credential test failed, see {guest.log}")
            print("PASS Linux user namespace and credential tests", flush=True)
        for i in range(args.repeat):
            log = guest.command("lxe run /opt/launch --version", 120)
            version = re.search(rb"Google Chrome [0-9.]+", log)
            launch = re.search(rb"spawn: '/System/var/lxe/rootfs/opt/launch' -> T(\d+) ", log)
            check(version and b"Launching Chrome as uid=1000 gid=1000" in log
                  and b"EXCEPTION:" not in log and launch
                  and re.search(rb"lxe exit: tid=" + launch[1] + rb" parent=\d+ code=0 ", log),
                  f"Chrome version check {i + 1} failed, see {guest.log}")
            print(f"{i + 1}/{args.repeat}", version[0].decode(), flush=True)
        guest.screenshot("version")
        if args.version_only:
            return

        start = guest.offset
        option = " --webgl" if args.webgl else " --software" if args.software else ""
        guest.enter("lxe gui /opt/launch" + option)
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
        if args.webgl:
            check(b"Requesting Chrome WebGL probe" in log, "restage the launcher for --webgl")
        check(re.search(presented, log), f"Chrome failed before first presentation, see {guest.log}")
        if args.webgl:
            await_marker(guest, start, "webgl-red", RED, webgl=True)
            guest.key("spc")
            await_marker(guest, start, "webgl-blue", BLUE, webgl=True)
            print("PASS Chrome WebGL red and blue gl.readPixels checks on the desktop")
            return
        await_marker(guest, start, "page", RED)
        guest.key("spc")
        await_marker(guest, start, "input", BLUE)
        print("PASS Chrome rendered the LXE test page and handled keyboard input", flush=True)
        if args.demo:
            verify_demo(guest, start)


if __name__ == "__main__":
    main()
