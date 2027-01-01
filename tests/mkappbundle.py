"""Check the bundle tool's Info.conf diagnostics against the kernel parser."""
from pathlib import Path
import re
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[1]
TOOL = Path(sys.argv[1]).resolve() if len(sys.argv) > 1 else ROOT / "build/buildsystem/mkappbundle"


def bundle(folder, capabilities, metadata=""):
    info = folder / "Info.conf"
    binary = folder / "Example"
    output = folder / "Example.app"
    fields = "id=test.example\nname=Example\nexec=Example\nversion=1.0\ncategory=Utilities\n"
    if capabilities:
        fields += f"capabilities={capabilities}\n"
    info.write_text(fields + metadata)
    binary.write_bytes(bytes(4096))
    result = subprocess.run([TOOL, "-i", info, "-e", binary, "-o", output],
                            capture_output=True, text=True)
    if result.returncode == 0:
        assert (output / info.name).read_bytes() == info.read_bytes()
        assert (output / binary.name).read_bytes() == binary.read_bytes()
    else:
        assert not output.exists()
    return result


def main():
    source = (ROOT / "kernel/src/task/capabilities.rs").read_text()
    parser = source.split("pub fn parse_capabilities(", 1)[1].split("\n}", 1)[0]
    names = re.findall(r'"(\w+)"\s*=>\s*CAP_\w+', parser)
    assert {"print", "camera", "filesystem"} <= set(names)
    with tempfile.TemporaryDirectory() as work:
        result = bundle(Path(work), ", ".join(names))
        assert result.returncode == 0, result.stderr
    with tempfile.TemporaryDirectory() as work:
        result = bundle(Path(work), "")
        assert result.returncode == 0, result.stderr
        advertised = result.stderr.split("Available:", 1)[1]
        assert set(re.findall(r"\w+", advertised)) == set(names), advertised
    for typo in ("printer", "cameras"):
        with tempfile.TemporaryDirectory() as work:
            result = bundle(Path(work), f"thread,{typo},filesystem")
            assert result.returncode == 1 and f"unknown capability '{typo}'" in result.stderr
    with tempfile.TemporaryDirectory() as work:
        result = bundle(Path(work), "print", "description=Text editor\nopens=.txt=text/plain .md\n")
        assert result.returncode == 0, result.stderr
    with tempfile.TemporaryDirectory() as work:
        # A program for many kinds of files, as long as confd takes them
        many = " ".join(f".kind{n}=application/x-kind" for n in range(40))
        result = bundle(Path(work), "print", f"opens={many}\n")
        assert result.returncode == 0, result.stderr
    with tempfile.TemporaryDirectory() as work:
        result = bundle(Path(work), "print", "open=.txt\n")
        assert result.returncode == 1 and "unknown key 'open'" in result.stderr
    print(f"{len(names)} kernel names, description and opens accepted, three typos rejected")


if __name__ == "__main__":
    main()
