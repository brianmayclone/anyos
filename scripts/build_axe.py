#!/usr/bin/env python3
"""Pinned downloads for the build scripts. Every file is checked before it is used."""
import base64
import hashlib
import os
from pathlib import Path
import subprocess
import tempfile

# Tools of the build computer. They never enter the system image.
D8 = ("r8-8.5.35.jar", "https://dl.google.com/dl/android/maven2/com/android/tools/r8/"
      "8.5.35/r8-8.5.35.jar",
      "4733945987ee0a840fafc34080b135259e01678412e07212b23f706334290294")
JDK = ("openjdk-21.0.2.tar.gz", "https://download.java.net/java/GA/jdk21.0.2/"
       "f2283984656d49d69e91c558476027ac/13/GPL/openjdk-21.0.2_linux-x64_bin.tar.gz",
       "a2def047a73941e01a73739f92755f86b895811afb1f91243db214cff5bdac3f")


# The same files in the source archive of Fedora, for when the first server
# cannot be reached. mesa.freedesktop.org only leads back to that one.
FEDORA = "https://src.fedoraproject.org/lookaside/pkgs/mesa"
MIRRORS = {
    "mesa-25.0.7.tar.xz": f"{FEDORA}/mesa-25.0.7.tar.xz/sha512/825bbd8bc5507de147488519786c0200afacf97dae621c80ead24b2c5dd55c5a"
                          "442757ac8452698ae611e9344025465080795cf8f2dc4eb7ce07b5cc521b2b5c/mesa-25.0.7.tar.xz",
    "mesa-25.1.9.tar.xz": f"{FEDORA}/mesa-25.1.9.tar.xz/sha512/27d7202968f5639dda590d3647d72c6857cac74031e273edd651fc8ed7f04bda"
                          "335bccd8a65a961cec368d45d6fe20d004b5375f095266459074f4bc74f5ed98/mesa-25.1.9.tar.xz",
}


def digest(path):
    with path.open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


def acquire(cache, spec):
    name, url, expected = spec
    final = cache / name
    if final.is_file() and digest(final) == expected:
        return final
    if os.getenv("ANYOS_AXE_OFFLINE") == "1":
        raise RuntimeError(f"offline AXE cache missing verified {name}")
    print(f"AXE: downloading {name}", flush=True)
    with tempfile.TemporaryDirectory(dir=cache) as tmp:
        target = Path(tmp) / name
        for address in filter(None, (url, MIRRORS.get(name))):
            done = subprocess.run(["curl", "--proto", "=https", "--proto-redir", "=https",
                                   "-fsSL", "--retry", "3", "--connect-timeout", "30",
                                   "--max-time", "1800", "-o", target, address])
            if done.returncode == 0:
                break
        done.check_returncode()
        if url.endswith("?format=TEXT"):
            target.write_bytes(base64.b64decode(target.read_bytes(), validate=True))
        if digest(target) != expected:
            raise RuntimeError(f"unexpected SHA-256 for {name}")
        target.replace(final)
    return final
