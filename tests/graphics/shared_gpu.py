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


def verify(guest):
    # EGL headless has no HMP screen surface. Wait for login's first frame.
    guest.wait(rb"\[UEFI\] Framebuffer:")
    time.sleep(1)
    guest.key("v")
    # Service logs can split the presentation marker on a busy COM1.
    guest.wait(rb"first_present tid=[\s\S]{0,256}?\d+ win=\d+ size=1024x768", 50)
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
    log = guest.command("gpuinfo --test", 35)
    for line in log.splitlines():
        if line.startswith((b"GPU backend", b"Compute ", b"2D ", b"Primary ", b"Ellipsoid ")):
            print(line.decode(errors="replace"))
    check(b"fragment-dispatch=true" in log, "missing compute dispatch")
    check(b"2D source-over test=passed" in log, "alpha blend failed")
    for shape in (b"Primary sphere", b"Ellipsoid"):
        check(re.search(shape + rb" rays path=FragmentShader pixels=6144 .*mismatches=0\b", log),
              "unexpected ray result")
    for fmt, size in ((b"F32", 74), (b"Q8_0", 74), (b"Q8_0", 8208), (b"Q8_0", 78), (b"Q8_0", 82)):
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
        print(command, flush=True)
        guest.enter(command)
        status = guest.wait(rb"lxe exit: tid=\d+ parent=\d+ code=\d+ ", 180)
        lines = status.replace(b"\r", b"").splitlines()
        for line in lines:
            if line.startswith(b"ai: "):
                print(line.decode(errors="replace"))
        check(status.endswith(b"code=0 "), "Qwen inference failed")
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
            out = guest.command(f"ai infer {mode} {path} 24 write a rust function to add two integers",
                                180).replace(b"\r", b"")
            check(b"ai: output=" + reference + b"\n" in out and b"ai: generated=24 " in out,
                  "Qwen Coder continuation differs from llama.cpp")
            used = 7024 if mode == "--gpu" else 0
            check(f"gpu_projections={used} eligible=7024".encode() in out, "wrong backend")
            for line in out.splitlines():
                if line.startswith(b"ai: "):
                    print(line.decode(errors="replace"))
    print("PASS", "Qwen2.5-Coder-1.5B" if coder else "Qwen2.5-0.5B",
          "Instruct Q8_0 CPU and shared GPU")


def forger(guest, ram, rate):
    from PIL import Image
    work = guest.log.parent
    keys = {"/": "shift-7", ".": "dot", "-": "slash", " ": "spc"}
    for char in "/Applications/Forger.app --showcase --fps-log":
        guest.key("shift-" + char.lower() if char.isupper() else keys.get(char, char))
    guest.key("ret")
    guest.wait(rb"\[forger/fps\].*?hw=1 game=1 size=800x600", 40)
    time.sleep(2)
    # HMP pmemsave can block the QEMU graphics thread. Sample the guest's
    # software scanout directly, including the compositor and window chrome.
    mapping = re.findall(rb"Framebuffer mapped to compositor at .*?"
                         rb"\(1024x768, pitch=4096, phys=(0x[0-9a-f]+)", guest.log.read_bytes())
    check(mapping, "unknown scanout format")
    phys = int(mapping[-1], 16)

    def framebuffer():
        ram.seek(phys)
        return Image.frombytes("RGB", (1024, 768), ram.read(1024 * 768 * 4), "raw", "BGRX")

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
    parser.add_argument("--forger", action="store_true", help="test and record Forger with ffmpeg")
    parser.add_argument("--capture-fps", type=int, choices=(30, 60), default=30)
    args = parser.parse_args()
    before = resolve(args.host_gpu, adapters())
    pci, vendor, chip, driver, node = before
    work = Path(tempfile.mkdtemp(prefix="shared-gpu-", dir=ROOT / "build"))
    print(work, flush=True)
    print("Shared EGL", pci, vendor, chip, driver, node, flush=True)
    serial = work / "guest.log"
    with tempfile.TemporaryDirectory(dir="/dev/shm" if args.forger else None) as tmp, \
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
        if args.forger:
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
                if args.inference:
                    inference(guest, args.inference)
                if args.qwen or args.qwen_coder:
                    qwen(guest, args.qwen or args.qwen_coder, bool(args.qwen_coder))
                if args.forger:
                    with ram.open("rb") as backing:
                        forger(guest, backing, args.capture_fps)
                check(not re.search(rb"EXCEPTION:|Thread Crash Report|PANIC", serial.read_bytes()),
                      "guest diagnostic")
            finally:
                proc.terminate()
                proc.wait(timeout=10)
    check(before == resolve(pci, adapters()), "render node or driver changed")
    print("PASS shared VirGL 2D, primary rays and 8516 projections")


if __name__ == "__main__":
    main()
