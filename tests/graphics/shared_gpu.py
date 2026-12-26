#!/usr/bin/env python3
"""Opt-in VirGL check using one shared host render node and a trusted anyOS snapshot."""
import argparse
from pathlib import Path
import re
import socket
from statistics import median
import subprocess
import sys
import tempfile
import time

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tests"))
sys.path.insert(0, str(ROOT / "scripts"))
from compat.run import Guest, check
from host_gpu import adapters, resolve


def checked_command(guest, command, timeout):
    """Match this terminal's child, including failures, then let the shell regain focus."""
    print(command, flush=True)
    guest.enter(command)
    log = guest.wait(guest.done.replace(b"code=0 ", rb"code=\d+ "), timeout)
    check(log.endswith(b"code=0 ") and b"[FATAL]" not in log and b"[ERROR]" not in log,
          f"{command} failed, see {guest.log}")
    time.sleep(.65)
    return log


def verify(guest):
    # EGL headless has no HMP screen surface. Wait for login's first frame.
    guest.wait(rb"\[UEFI\] Framebuffer:")
    time.sleep(1)
    guest.key("v")
    guest.wait_login_ready(50)
    time.sleep(.8)
    guest.key("right")
    time.sleep(.5)
    guest.key("ret")
    guest.wait(rb"authenticated as root|authentication complete, uid=0|dock: screen_size=", 20)
    time.sleep(4)
    guest.key("alt-r")
    guest.wait(rb"580x64|spawn: ./System/Runner.app.", 20)
    time.sleep(.8)
    guest.enter("terminal")
    result = guest.wait(rb"spawn: '/Applications/Terminal.app' -> T\d+ ", 20)
    tid = re.search(rb"-> T(\d+) $", result)[1]
    guest.wait(rb"first_present tid=" + tid + rb"\b|win=\d+ size=640x400", 15)
    guest.done = rb"lxe exit: tid=\d+ parent=" + tid + rb" code=0 "
    time.sleep(1)
    log = checked_command(guest, "gpuinfo --test", 35)
    for line in log.splitlines():
        if line.startswith((b"GPU backend", b"Compute ", b"2D ", b"Primary ", b"Ellipsoid ", b"Path tracing ")):
            print(line.decode(errors="replace"))
    check(b"fragment-dispatch=true" in log, "missing compute dispatch")
    check(b"2D source-over test=passed" in log, "alpha blend failed")
    for shape in (b"Primary sphere", b"Ellipsoid"):
        check(re.search(shape + rb" rays path=FragmentShader pixels=6144 .*mismatches=0\b", log),
              "unexpected ray result")
    check(re.search(rb"Path tracing path=FragmentShader samples=8 pixels=49152 changes=[1-9]\d* mismatches=0\b", log),
          "path sampling differs from CPU or hardware dispatch unavailable")
    for fmt, size in ((b"F32", 74), (b"Q8_0", 74), (b"Q8_0", 8208), (b"Q8_0", 78),
                      (b"Q8_0", 82), (b"Q8_0", 57456), (b"F32", 546)):
        check(b"Compute %s path=Some(Fragment) outputs=%d mismatches=0" % (fmt, size) in log,
              "unexpected matrix result")
    check(not re.search(rb"EXCEPTION:|Thread Crash Report|PANIC", guest.log.read_bytes()),
          "guest diagnostic")


def inference(guest, path):
    prefix = b"ai: output=, there was a little girl named Lily. She loved to play outside in the "
    for model in ("demo", path, "--cpu " + path, "--gpu " + path):
        log = guest.command("ai bench " + model, 90).replace(b"\r", b"")
        for line in log.splitlines():
            if line.startswith(b"ai: "):
                print(line.decode(errors="replace"))
        check(b"generated=24 " in log and b"runs=31 " in log, "incomplete inference test")
        tail = b"p" if model == "demo" else b"sunshine. One day,"
        check(prefix + tail in log.splitlines(), "wrong greedy completion")
        if model.startswith("--cpu "):
            check(b"ai: selected=CPU " in log and b"ai: gpu_projections=0 eligible=864" in log,
                  "unexpected reference backend")
        if model.startswith("--gpu "):
            check(b"ai: selected=GPU fragment GEMV + CPU" in log, "unexpected compute backend")
            check(b"ai: gpu_projections=864 eligible=864" in log, "incomplete GPU inference")
    print("PASS matching 24-token completions and all 36 x 24 Q8 output projections")


def qwen(guest, path, coder):
    prompt = "what is the capital of france answer with one word"
    for mode in ("--cpu", "--gpu"):
        command = f"ai infer {mode} {path} 8 {prompt}"
        # Match only this terminal's child and allow the shell to regain
        # focus before entering the next command, as for the longer prompt.
        status = checked_command(guest, command, 180)
        lines = status.replace(b"\r", b"").splitlines()
        for line in lines:
            if line.startswith(b"ai: "):
                print(line.decode(errors="replace"))
        check(b"ai: output=Paris" in lines and b"ai: generated=1 " in status,
              "Qwen2.5 chat result differs from the greedy reference")
        counts = re.search(rb"gpu_projections=(\d+) eligible=(\d+)", status)
        # 29 prompt tokens plus one to predict EOS. The 1.5B model also
        # offloads attention Q and output for every layer.
        expected = 30 * (28 * 5 if coder else 24 * 3) + 2
        check(counts and int(counts[2]) == expected, "missing projection counters")
        if mode == "--cpu":
            check(int(counts[1]) == 0, "unexpected GPU execution")
            eligible = int(counts[2])
        else:
            check(b"selected=GPU fragment GEMV + CPU" in status, "unexpected GPU backend")
            check(int(counts[1]) == int(counts[2]) == eligible, "incomplete Qwen projections")
    if coder:
        # 27 ChatML input tokens, 24 generated and 50 transformer steps.
        reference = (b"Certainly! Below is a simple Rust function that takes two integers "
                     b"as input and returns their sum:\n\n```rust\nfn add")
        for mode in ("--cpu", "--gpu"):
            out = checked_command(guest,
                f"ai bench-chat {mode} {path} 24 write a rust function to add two integers",
                240).replace(b"\r", b"")
            for line in out.splitlines():
                if line.startswith(b"ai: "):
                    print(line.decode(errors="replace"))
            check(b"ai: output=" + reference + b"\n" in out and b"ai: generated=24 " in out,
                  "Qwen Coder continuation differs from llama.cpp")
            used = 7024 if mode == "--gpu" else 0
            check(f"ai: gpu_projections={4 * used} eligible=28096".encode() in out,
                  "wrong projection total")
            samples = re.findall(rb"ai: warm_run=(\d+) elapsed_ms=(\d+) gpu_projections=(\d+) "
                                 rb"eligible=7024 gpu_batches=(\d+) gpu_gemv=(\d+)", out)
            check(len(samples) == 3, "missing warm timing samples")
            timing = re.search(rb"cold_ms=(\d+) runs=3 warm_ms=(\d+) tokens/s=(\d+)", out)
            check(timing and int(timing[1]) > 0 and
                  sum(int(sample[1]) for sample in samples) == int(timing[2]), "inconsistent timing")
            for i, sample in enumerate(samples, 1):
                run, elapsed, completed, batches, singles = map(int, sample)
                check(run == i and elapsed > 0 and completed == used, "wrong execution path")
                expected = (560, 3244) if used else (0, 0)
                check((batches, singles) == expected, "wrong number of batched or single calls")
    # The MCP server owns and reuses a single set of GPU weights. Its
    # counters are checked per request, independently of earlier successes.
    mcp = checked_command(guest, f"ai selftest --gpu {path}", 180).replace(b"\r", b"")
    for line in mcp.splitlines():
        if line.startswith(b"ai: "):
            print(line.decode(errors="replace"))
    responses = re.findall(rb"ai: MCP GPU run=(\d+) elapsed_ms=\d+ output=Paris\n", mcp)
    check(responses == [b"1", b"2"] and b"ai: PASS resident MCP GPU" in mcp,
          "resident MCP server failed Qwen GPU checks")
    print("PASS", "Qwen2.5-Coder-1.5B" if coder else "Qwen2.5-0.5B",
          "Instruct Q8_0 CPU and shared GPU")


def screen_pages(ram, phys, count):
    """Physical pages of a screen that did not fit into one piece of memory.

    The kernel keeps them as a list of addresses, which begins with the known
    first one. Every entry is checked, so nothing else passes for it."""
    import mmap
    import os
    import struct
    size = os.fstat(ram.fileno()).st_size
    with mmap.mmap(ram.fileno(), 0, prot=mmap.PROT_READ) as memory:
        at = memory.find(struct.pack("<Q", phys))
        while at >= 0:
            if at % 8 == 0 and at + 8 * count <= size:
                pages = struct.unpack_from(f"<{count}Q", memory, at)
                if all(p % 4096 == 0 and 0 < p < size + (1 << 30) for p in pages) and len(set(pages)) == count:
                    return pages
            at = memory.find(struct.pack("<Q", phys), at + 1)
    raise RuntimeError("the pages of the screen were not found in guest memory")


def scanout(guest, ram):
    from PIL import Image
    # HMP pmemsave can block the QEMU graphics thread. Sample the guest's
    # software scanout directly, including the compositor and window chrome.
    import os
    mapped = re.compile(rb"Framebuffer mapped to compositor at [^\r\n]*?"
                        rb"\((\d+)x(\d+), pitch=(\d+), phys=(0x[0-9a-fA-F]+)")
    scattered = re.compile(rb"VirtIO GPU: display \d+x\d+ resource=\d+ fb=(0x[0-9a-fA-F]+) "
                           rb"\(\d+ pages, scatter-gather\)")
    position, tail, mode = 0, b"", None
    # Screens in several pieces by their first address, and the pieces in use.
    split, pieces = set(), (None, [])

    def offset(phys, size):
        # The PC machine of QEMU leaves a hole below 4 GiB. Memory above it goes
        # on in the file where the lower part ends.
        if phys >= 4 << 30:
            phys += (3 << 30 if size >= 0xE0000000 else min(size, 0xE0000000)) - (4 << 30)
        return phys

    def framebuffer():
        nonlocal position, tail, mode, pieces
        # The guest reallocates its framebuffer on mode changes. Consume only
        # appended serial data and retain an incomplete last line across reads.
        with guest.log.open("rb") as log:
            log.seek(position)
            chunk = tail + log.read()
            position = log.tell()
        lines, _, tail = chunk.rpartition(b"\n")
        tail = tail[-512:]
        split.update(int(match[1], 16) for match in scattered.finditer(lines))
        for match in mapped.finditer(lines):
            w, h, stride = map(int, match.groups()[:3])
            mode = (w, h, stride, int(match[4], 16))
        check(mode, "unknown scanout format")
        w, h, stride, phys = mode
        size = os.fstat(ram.fileno()).st_size
        check(0 < w * 4 <= stride and 0 < stride * h <= 128 << 20, "invalid scanout extent")
        if pieces[0] != mode:
            pages = [phys]
            if phys in split:
                pages = screen_pages(ram, phys, -(-stride * h // 4096))
            runs = []
            for page in pages:
                if runs and page == runs[-1][0] + runs[-1][1]:
                    runs[-1][1] += 4096
                else:
                    runs.append([page, 4096 if phys in split else stride * h])
            pieces = (mode, [(offset(at, size), long) for at, long in runs])
        check(all(at + long <= size for at, long in pieces[1]), "invalid scanout extent")
        data = b"".join(os.pread(ram.fileno(), long, at) for at, long in pieces[1])[:stride * h]
        return Image.frombytes("RGB", (w, h), data, "raw", "BGRX", stride, 1)

    return framebuffer


def glx_window(image, background):
    """Find the GLX client by its clear color, independent of desktop placement."""
    from PIL import ImageChops
    width, height = 448, 256
    channels = [plane.point([255 if abs(i - c) <= 4 else 0 for i in range(256)])
                for plane, c in zip(image.split(), background)]
    mask = ImageChops.multiply(ImageChops.multiply(*channels[:2]), channels[2])
    if mask.histogram()[255] < width * height * 65 // 100:
        return None
    # Long runs exclude unrelated pixels in the wallpaper or the terminal.
    runs = [divmod(match.start(), image.width)
            for match in re.finditer(rb"\xff{100,}", mask.tobytes())]
    if not runs:
        return None
    x = min(col for _, col in runs)
    y = min(row for row, _ in runs)
    if x + width > image.width or y + height > image.height:
        return None
    if mask.crop((x, y, x + width, y + height)).histogram()[255] < width * height * 65 // 100:
        return None
    # Check the displayed orientation and interpolation independently from GL readback.
    for dx, dy, expected in ((112, 64, (191, 21, 43)), (336, 64, (21, 191, 43)),
                             (224, 192, (21, 21, 213)), (224, 96, (85, 85, 85))):
        rgb = image.getpixel((x + dx, y + height - 1 - dy))
        if any(abs(a - b) > 10 for a, b in zip(rgb, expected)):
            return None
    return x, y


def glx(guest, ram, direct=False, *, cpu=False, compute=False, gl45=False):
    """Run the Mesa client staged at /opt/glxgpu in the LXE rootfs."""
    if cpu:
        from PIL import Image
        check(not direct and ram is None, "CPU fallback requires standard VGA")

        def framebuffer():
            path = guest.log.with_name("glx-scanout.ppm")
            try:
                guest.send(f'screendump "{path}"')
                with Image.open(path) as image:
                    return image.convert("RGB")
            finally:
                path.unlink(missing_ok=True)
    else:
        framebuffer = scanout(guest, ram)
    start = guest.offset
    prefix = "virpipe" if direct else "glx-cpu" if cpu else "glx"
    command = "lxe gui --virgl /opt/glxgpu" if direct else "lxe gui --indirect /opt/glxgpu"
    guest.enter(command + (" --cpu" if cpu else " --gl45" if gl45 else " --compute" if compute else ""))
    done = guest.done.replace(b"code=0 ", rb"code=\d+ ")
    failure = rb"GLXGPU_ERROR|EXCEPTION:|Thread Crash Report|KERNEL PANIC|" + done
    for i, background in enumerate(((18, 46, 87), (153, 54, 24))):
        marker = f"GLXGPU frame={i}".encode()
        status = guest.wait(marker + b"|" + failure, 60)
        if not status.endswith(marker):
            framebuffer().save(guest.log.parent / f"{prefix}-{i}-failed.png")
            raise RuntimeError(f"GLX readback failed, see {guest.log}")
        deadline = time.monotonic() + 10
        while time.monotonic() < deadline:
            image = framebuffer()
            where = glx_window(image, background)
            if where is not None:
                image.save(guest.log.parent / f"{prefix}-{i}.png")
                print("GLX frame", i, "visible at", where, flush=True)
                break
            time.sleep(.2)
        else:
            image.save(guest.log.parent / f"{prefix}-{i}-failed.png")
            raise TimeoutError(f"GLX frame {i} missing from the desktop, see {guest.log}")
        guest.key("spc")
    status = guest.wait(done, 60 if cpu else 30)
    log = guest.log.read_bytes()[start:guest.offset]
    launch = re.search(rb"spawn: '/System/bin/lxegui' -> T(\d+) ", log)
    check(status.endswith(b"code=0 ") and launch and
          re.search(rb"lxe exit: tid=\d+ parent=" + launch[1] + rb" code=0 ", log) and
          b"GLXGPU_OK" in log and b"GLXGPU_ERROR" not in log,
          f"GLX client or launcher failed, see {guest.log}")
    pattern = (rb"GLXGPU direct vendor=[^\r\n]+ renderer=virgl[^\r\n]*" if direct else
               rb"GLXGPU indirect vendor=anyOS renderer=[^\r\n]*anyOS virgl[^\r\n]*")
    if cpu:
        pattern = rb"GLXGPU indirect vendor=anyOS renderer=anyOS libgl software indirect GLX"
    renderer = re.search(pattern, log)
    check(renderer, "wrong or missing GLX renderer")
    check(b"GLXGPU transformed triangle and quad PASS" in log,
          "missing GLX transform check, restage /opt/glxgpu from tests/compat/linux_glx_gpu.c")
    if direct:
        check(b"GLXGPU ES profile PASS" in log, "GLX ES profile readback missing")
    if compute:
        core = re.search(rb"GLXGPU core profile [^\r\n]+", log)
        check(core and b"GLXGPU compute PASS" in log, "GLX compute readback missing")
        print(core[0].decode(errors="replace"))
        print("PASS GLSL compute, 4 work groups, 32 verified SSBO values")
    if gl45:
        check(b"GLXGPU persistent coherent PASS" in log, "persistent storage test missing")
        print("PASS OpenGL 4.5 core, direct state access and coherent mapped storage")
    if cpu:
        check(b"GLXGPU software context recreation PASS" in log,
              "software context recreation or viewport check missing")
    timing = re.search(rb"GLXGPU swaps=120 elapsed_ms=\d+", log)
    check(timing, "incomplete GLX swap sequence")
    print(renderer[0].decode(errors="replace"))
    print(timing[0].decode())
    print("PASS Linux", "direct Mesa" if direct else "indirect",
          "GLX, two desktop frames, transformed triangle and quad, keys and clean exit")
    time.sleep(.65)


def forger(guest, ram, rate):
    work = guest.log.parent
    keys = {"/": "shift-7", ".": "dot", "-": "slash", " ": "spc"}
    for char in "/Applications/Forger.app --showcase --fps-log":
        guest.key("shift-" + char.lower() if char.isupper() else keys.get(char, char))
    guest.key("ret")
    guest.wait(rb"\[forger/fps\].*?hw=1 game=1 size=800x600", 40)
    time.sleep(2)
    framebuffer = scanout(guest, ram)
    begin = guest.log.stat().st_size
    sample = framebuffer()
    sample.save(work / "window.png")
    seconds = 15
    actions = {1: "left 260", 3: "w 450", 5: "alt-ret 100", 6: "right 410",
               8: "spc 100", 10: "left 320", 12: "alt-ret 100", 13: "right 200"}
    cmd = ["ffmpeg", "-loglevel", "error", "-n", "-f", "rawvideo", "-pix_fmt", "rgb24",
           "-s", "1024x768", "-r", str(rate), "-i", "pipe:0", "-an", "-c:v", "libx264",
           "-threads", "3", "-preset", "veryfast", "-crf", "15", "-pix_fmt", "yuv420p",
           "-movflags", "+faststart", str(work / "forger.mp4")]
    changed = missed = 0
    last = sample.tobytes()
    with subprocess.Popen(cmd, stdin=subprocess.PIPE) as video:
        start = time.monotonic()
        for frame in range(rate * seconds):
            if frame % rate == 0 and frame // rate in actions:
                guest.send("sendkey " + actions[frame // rate])
            wait = start + frame / rate - time.monotonic()
            if wait < -1 / rate:
                missed += 1
            else:
                time.sleep(max(0, wait))
                sample = framebuffer()
                data = sample.tobytes()
                changed += data != last
                last = data
            video.stdin.write(last)
            if frame == rate * 8:
                sample.save(work / "fullscreen.png")
        video.stdin.close()
        check(video.wait() == 0, "could not encode recording")
    print(f"Recorded {changed} changes in {seconds * rate} frames at {rate} Hz, {missed} late samples")
    log = guest.log.read_bytes()[begin:]
    windows = re.findall(rb"\[forger/fps\] .*?fps=(\d+) hw=(\d) game=(\d) size=(\d+x\d+)", log)
    check(windows and all(hw == game == b"1" for _, hw, game, _ in windows), "renderer changed")
    for size in (b"800x600", b"1024x768"):
        fps = [int(f) for f, _, _, s in windows if s == size]
        print("Forger", size.decode(), fps)
        check(len(fps) >= 3 and min(fps) > 0, "missing frames")
        print("Median FPS", median(fps))
    check(windows[0][3] == windows[-1][3] == b"800x600", "window did not return")
    check(changed > rate, "no visible motion")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--host-gpu", required=True, help="PCI address or unambiguous vendor")
    parser.add_argument("--image", type=Path, default=ROOT / "build/anyos-uefi.img")
    parser.add_argument("--qemu", default="qemu-system-x86_64")
    parser.add_argument("--ovmf", default="/usr/share/qemu/OVMF.fd")
    parser.add_argument("--inference", help="guest path to stories15M-q8_0.gguf for ai bench")
    models = parser.add_mutually_exclusive_group()
    models.add_argument("--qwen", help="guest path to qwen2.5-0.5b-instruct-q8_0.gguf")
    models.add_argument("--qwen-coder", help="guest path to qwen2.5-coder-1.5b-instruct-q8_0.gguf")
    parser.add_argument("--paths", action="store_true", help="render and open the 64-sample path preview")
    parser.add_argument("--glx", action="store_true",
                        help="test indirect Linux GLX with tests/compat/linux_glx_gpu.c installed as /opt/glxgpu")
    parser.add_argument("--virpipe", action="store_true",
                        help="test direct Mesa VirGL via lxe gui --virgl with /opt/glxgpu")
    parser.add_argument("--virpipe-compute", action="store_true",
                        help="also request direct GL 4.2 core with compute extensions and verify GPU output through an SSBO")
    parser.add_argument("--virpipe-gl45", action="store_true",
                        help="require GL 4.5 core, named buffer storage and coherent CPU/GPU round trips")
    parser.add_argument("--forger", action="store_true", help="test and record Forger with ffmpeg")
    parser.add_argument("--capture-fps", type=int, choices=(30, 60), default=30)
    args = parser.parse_args()
    if args.virpipe_gl45:
        args.virpipe_compute = True
    if args.virpipe_compute:
        args.virpipe = True
    before = resolve(args.host_gpu, adapters())
    pci, vendor, chip, driver, node = before
    work = Path(tempfile.mkdtemp(prefix="shared-gpu-", dir=ROOT / "build"))
    print(work, flush=True)
    print("Shared EGL", pci, vendor, chip, driver, node, flush=True)
    serial = work / "guest.log"
    capture = args.forger or args.paths or args.glx or args.virpipe
    with tempfile.TemporaryDirectory(dir="/dev/shm" if capture else None) as tmp, \
            socket.socket(socket.AF_UNIX) as sock:
        monitor = str(Path(tmp) / "monitor")
        memory = 8192 if args.qwen_coder else (4096 if args.qwen else 2048)
        cmd = [args.qemu, "-enable-kvm", "-cpu", "host", "-smp", "4", "-m", str(memory),
               "-nic", "none", "-vga", "none", "-device", "virtio-vga-gl,xres=1024,yres=768",
               "-display", f"egl-headless,rendernode={node}", "-no-reboot",
               "-drive", f"if=pflash,readonly=on,format=raw,file={args.ovmf}",
               "-drive", f"if=none,id=os,format=raw,snapshot=on,file={args.image}",
               "-device", "ahci,id=ahci0", "-device", "ide-hd,drive=os,bus=ahci0.0",
               "-serial", f"file:{serial}", "-monitor", f"unix:{monitor},server=on,wait=off"]
        if capture:
            ram = Path(tmp) / "ram"
            cmd.extend(["-object", f"memory-backend-file,id=ram,size={memory}M,mem-path={ram},share=on",
                        "-machine", "memory-backend=ram"])
        with (work / "qemu.log").open("wb") as stream, subprocess.Popen(
                cmd, stdout=stream, stderr=subprocess.STDOUT) as proc:
            try:
                for _ in range(120):
                    if Path(monitor).exists() or proc.poll() is not None:
                        break
                    time.sleep(.1)
                sock.settimeout(8)
                sock.connect(monitor)
                guest = Guest(proc, sock, serial, tcg=False)
                verify(guest)
                if args.glx:
                    with ram.open("rb") as backing:
                        glx(guest, backing)
                if args.virpipe:
                    with ram.open("rb") as backing:
                        glx(guest, backing, direct=True, compute=args.virpipe_compute, gl45=args.virpipe_gl45)
                if args.inference:
                    inference(guest, args.inference)
                if args.qwen or args.qwen_coder:
                    qwen(guest, args.qwen or args.qwen_coder, bool(args.qwen_coder))
                if args.paths:
                    log = checked_command(guest, "gpuinfo --paths /tmp/scene.bmp", 60)
                    line = re.search(rb"Path preview 480x320 samples=64 shader=64 elapsed_ms=\d+ file=/tmp/scene.bmp", log)
                    check(line, "path preview did not use all 64 driver samples")
                    print(line[0].decode())
                    guest.enter("open /tmp/scene.bmp")
                    started = guest.wait(rb"spawn: '/Applications/Image Viewer.app'|"
                                         rb"\[permdialog\] entering event loop", 15)
                    if started.endswith(b"entering event loop"):
                        check(b"app_id='com.anyos.image-viewer'" in started,
                              "unexpected permission dialog in snapshot")
                        guest.key("ret")
                        guest.wait(rb"spawn: '/Applications/Image Viewer.app'", 15)
                    time.sleep(2)
                    with ram.open("rb") as backing:
                        preview = scanout(guest, backing)()
                        preview.save(work / "paths.png")
                        # Image Viewer centers the 480 x 320 BMP at native size.
                        # Probe sky, emitter and diffuse sphere separately.
                        for xy, expected in (((320, 277), (125, 165, 220)),
                                             ((446, 317), (255, 238, 191)),
                                             ((447, 410), (126, 81, 64))):
                            rgb = preview.getpixel(xy)
                            check(max(abs(a - b) for a, b in zip(rgb, expected)) <= 10,
                                  f"unexpected path preview at {xy}: {rgb}")
                    if args.forger:
                        guest.key("alt-f4")
                        time.sleep(1)
                if args.forger:
                    with ram.open("rb") as backing:
                        forger(guest, backing, args.capture_fps)
                check(not re.search(rb"EXCEPTION:|Thread Crash Report|PANIC", serial.read_bytes()),
                      "guest diagnostic")
            finally:
                proc.terminate()
                proc.wait(timeout=10)
    check(before == resolve(pci, adapters()), "render node or driver changed")
    print("PASS shared VirGL 2D, primary rays, 49152 path samples and 66518 projection outputs")


if __name__ == "__main__":
    main()
