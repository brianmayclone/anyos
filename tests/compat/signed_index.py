"""Package lists for tests. LXE only takes lists that Debian signed. A copy of
the lxe program gets the key of the test in place of one of Debian's keys."""
import hashlib
from pathlib import Path
import subprocess
import tempfile

CACHE = "/System/var/lxe/cache/bookworm"
KEY = Path(__file__).parents[2] / "libs/liblxecore/keys/debian-release-12.asc"


def entry(control, name, data):
    """The paragraph of a package archive in the list."""
    return (f"{control}Filename: pool/{name}.deb\nSize: {len(data)}\n"
            f"SHA256: {hashlib.sha256(data).hexdigest()}\n\n")


def sign(out, binary, index):
    """Returns the changed lxe program and the files of the list for the cache."""
    out = Path(out)
    index = index if isinstance(index, bytes) else index.encode()
    release = (f"Suite: oldstable\nCodename: bookworm\nSHA256:\n {hashlib.sha256(index).hexdigest()} "
               f"{len(index)} main/binary-amd64/Packages\n")
    # The path of the socket of gpg-agent must be short.
    with tempfile.TemporaryDirectory(prefix="gpg-", dir="/tmp") as home:
        gpg = ["gpg", "--homedir", home, "--batch", "-q", "--passphrase", ""]
        subprocess.run([*gpg, "--quick-gen-key", "Test", "ed25519", "sign", "never"], check=True, stderr=subprocess.DEVNULL)
        key = subprocess.run([*gpg, "--armor", "--export"], check=True, capture_output=True).stdout
        signed = subprocess.run([*gpg, "--digest-algo", "SHA256", "--clearsign"], check=True,
                                input=release.encode(), capture_output=True).stdout
        subprocess.run(["gpgconf", "--homedir", home, "--kill", "all"], check=False)
    old, code = KEY.read_bytes(), Path(binary).read_bytes()
    assert code.count(old) == 1 and len(key) <= len(old), (code.count(old), len(key), len(old))
    program = out / "lxe-test-key"
    program.write_bytes(code.replace(old, key.ljust(len(old), b"\n")))
    program.chmod(0o755)
    (out / "Packages").write_bytes(index)
    (out / "InRelease").write_bytes(signed)
    return program, [(out / "Packages", CACHE + "/debian-bookworm-amd64-Packages"),
                     (out / "InRelease", CACHE + "/debian-bookworm-InRelease")]
