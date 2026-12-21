#!/usr/bin/env python3
"""Verify an unpacked Linux x64 JDK in an isolated LXE guest."""
from hashlib import sha256
from pathlib import Path
import re
import shutil
import subprocess
import time
from urllib.request import urlopen

from linux_gui import HERE, boot, check, parser, stage

JAVA = "/opt/jdk/bin/java"


def stage_lwjgl(opt):
    """Fetch only the pinned Java bindings and their x86-64 Linux libraries."""
    jars = opt / "lwjgl"
    jars.mkdir()
    for line in (HERE / "lwjgl.sha256").read_text().splitlines():
        digest, name = line.split()
        module, version, _ = re.fullmatch(r"(lwjgl(?:-[a-z]+)?)-([\d.]+)(-natives-linux)?\.jar", name).groups()
        url = f"https://repo.maven.apache.org/maven2/org/lwjgl/{module}/{version}/{name}"
        with urlopen(url, timeout=30) as response:
            data = response.read(2 * 1024 * 1024)
        check(sha256(data).hexdigest() == digest, f"Bad SHA-256 for {name}")
        (jars / name).write_bytes(data)
    shutil.copyfile(HERE / "java_lwjgl.java", opt / "java_lwjgl.java")


def install(args):
    root = args.jdk.resolve()
    release = (root / "release").read_text()
    check('OS_NAME="Linux"' in release and 'OS_ARCH="x86_64"' in release,
          "Use the Linux x86-64 JDK archive")
    check((root / "bin/java").is_file() and (root / "lib/modules").is_file(),
          "Incomplete JDK")

    def prepare(_, opt):
        # Stage a private runtime. Do not change Debian's java alternatives.
        for directory in ("bin", "lib", "conf", "legal"):
            shutil.copytree(root / directory, opt / "jdk" / directory,
                            ignore=shutil.ignore_patterns("src.zip"))
        shutil.copyfile(root / "release", opt / "jdk/release")
        for source in ("java_runtime.java", "virtualmachine.java"):
            shutil.copyfile(HERE / source, opt / source)
        if args.lwjgl:
            stage_lwjgl(opt)
        subprocess.run(["cc", "-O2", "-fPIC", "-shared", HERE / "java_graphics.c",
                        "-lglfw", "-lGL", "-o", opt / "libgraphics.so"], check=True)

    disk = stage(args, prepare)
    with boot(args, disk, install=True) as guest:
        for packages in (
            "base-files libc-bin coreutils dash libstdc++6 zlib1g libglfw3 libopengl0 libgl1 "
            "libglx-mesa0 libgl1-mesa-dri libasound2 ca-certificates fonts-dejavu-core fontconfig",
            "libvulkan1 mesa-vulkan-drivers",
        ):
            guest.command("lxe apt install -y " + packages, 1500)
        guest.enter("sync")
        time.sleep(3)
    return disk


def verify(guest, args):
    def run(command):
        result = guest.command(command, 180)
        check(not re.search(rb"EXCEPTION:|Thread Crash Report|KERNEL PANIC", result),
              f"Guest fault during {command}, see {guest.log}")
        return result

    out = run(f"lxe run --user {JAVA} -version")
    version = re.search(rb'openjdk version "([0-9.]+)"', out)
    check(version and int(version[1].split(b".")[0]) >= 25, "Expected OpenJDK 25 or later")
    print("OpenJDK", version[1].decode(), flush=True)
    out = run(f"lxe run --user {JAVA} /opt/java_runtime.java")
    for probe in ("TLS_INIT", "VTHREAD", "ARCHIVE", "LOOPBACK"):
        check(f"LXE_JAVA_{probe}_OK".encode() in out, f"Missing {probe} result")
        print(probe, "PASS", flush=True)
    out = run(f"lxe gui --user {JAVA} /opt/virtualmachine.java gl")
    check(b"LXE_JAVA_OK" in out and b"LXE_JAVA_GL_OK" in out, "JIT or pixel readback failed")
    renderers = re.findall(rb"Java GL renderer: ([^\r\n]+)", out)
    check(len(renderers) == 2, "GLFW did not reconnect")
    check(out.count(b"GLFW vulkan loader and ICD: 1") == 2, "Missing Vulkan loader or ICD")
    if args.host_gpu:
        check(all(b"virgl" in name.lower() for name in renderers), "VirGL was not selected")
    for name in renderers:
        print("Java GL renderer", name.decode("utf-8", "replace"), flush=True)
    print("JNI, GL readback and Vulkan loader PASS", flush=True)
    if args.lwjgl:
        out = run(f"lxe gui --user {JAVA} -cp /opt/lwjgl/* /opt/java_lwjgl.java")
        for probe in ("MEMORY", "GL", "AUDIO"):
            check(f"LXE_LWJGL_{probe}_OK".encode() in out, f"Missing LWJGL {probe} result")
        check(b"LWJGL renderer " + renderers[0] in out, "LWJGL renderer changed")
        print("LWJGL jemalloc, GL readback and OpenAL playback PASS", flush=True)


def verify_audio(path):
    from audacity import RATE, frequency, read_pcm

    samples = read_pcm(path, 2)
    start = next((i for i, sample in enumerate(samples) if abs(sample) > 500), None)
    check(start is not None, "Silent LWJGL audio output")
    segment = samples[start + RATE // 4:start + 3 * RATE // 4]
    check(len(segment) == RATE // 2, "Short LWJGL audio output")
    frequency(segment, 440)


def main():
    cli = parser()
    cli.description = __doc__
    cli.add_argument("--jdk", type=Path, help="Unpacked Linux x86-64 OpenJDK 25+")
    cli.add_argument("--lwjgl", action="store_true",
                     help="Test LWJGL 3.4.1. New images fetch pinned JARs from Maven Central.")
    args = cli.parse_args()
    check(bool(args.jdk) != bool(args.image), "Supply either --jdk or --image")
    args.output = args.output.resolve()
    args.output.mkdir(exist_ok=True, parents=True)
    disk = args.image.resolve() if args.image else install(args)
    if args.lwjgl:
        args.audio_capture = args.output / "playback.wav"
    with boot(args, disk) as guest:
        verify(guest, args)
    if args.lwjgl:
        verify_audio(args.audio_capture)


if __name__ == "__main__":
    main()
