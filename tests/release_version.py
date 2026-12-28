"""Check the same version helper used by CMake, CI and both build scripts."""
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path


def check(root):
    def run(*cmd):
        return subprocess.check_output(cmd, cwd=root, text=True).strip()

    def version(*args):
        return run(sys.executable, "scripts/version.py", *args)

    def commit():
        run("git", "-c", "user.name=Test", "-c", "user.email=test@example.invalid",
            "commit", "-qam", "test", "--allow-empty")

    (root / "scripts").mkdir()
    shutil.copyfile(Path(__file__).resolve().parents[1] / "scripts/version.py",
                    root / "scripts/version.py")
    (root / "VERSION").write_text("0.4.99\n")
    assert version() == "0.4.99"
    run("git", "init", "-q")
    run("git", "add", ".")
    commit()
    assert version() == "0.4.99"
    commit()
    assert version() == version() == "0.4.100"
    assert version("none") == "0.4.99"
    assert not run("git", "status", "--porcelain")
    assert version("minor") == version() == "0.5.101"
    commit()
    assert version() == "0.5.101"
    commit()
    assert version() == "0.5.102"
    assert version("major") == version() == "1.0.103"


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as work:
        check(Path(work))
    print("Release version tests passed")
