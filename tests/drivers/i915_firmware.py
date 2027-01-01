#!/usr/bin/env python3
"""scripts/stage_i915_firmware.py: complete, changed on the way, and without a network."""
import hashlib
from pathlib import Path
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[2]
NAMES = ("LICENSE.i915", "i915/kbl_dmc_ver1_04.bin")
CALL = """
import sys
sys.path.insert(0, sys.argv.pop(1))
import stage_i915_firmware as s
from pathlib import Path
s.MIRRORS, s.MANIFEST = [m + "%s" for m in sys.argv.pop(1).split(",")], Path(sys.argv.pop(1))
s.main()
"""


def main():
    with tempfile.TemporaryDirectory() as work:
        work = Path(work)
        good, bad, root, stamp = work / "good", work / "bad", work / "root", work / "stamp"
        for folder in (good, bad):
            (folder / "i915").mkdir(parents=True)
            for name in NAMES:
                (folder / name).write_bytes(name.encode())
        (bad / NAMES[1]).write_bytes(b"changed")
        manifest = work / "firmware.sha256"
        manifest.write_text("".join(f"{hashlib.sha256(n.encode()).hexdigest()} {n}\n" for n in NAMES))
        firmware = root / "System/Drivers/firmware/i915"

        def run(*sources):
            mirrors = ",".join(f"{s.as_uri()}/" for s in sources)
            return subprocess.run([sys.executable, "-c", CALL, ROOT / "scripts", mirrors, manifest, root, stamp],
                                  capture_output=True, text=True)

        result = run(work / "nowhere", good)  # the second source helps out
        assert result.returncode == 0 and stamp.exists(), result.stderr
        assert (firmware / "kbl_dmc_ver1_04.bin").read_bytes() == NAMES[1].encode()
        assert (firmware / "LICENSE.i915").exists() and (firmware / "ORIGIN.txt").exists()
        assert (root / "System/share/licenses/i915-firmware/LICENSE.i915").exists()
        result = run(bad)
        assert result.returncode != 0 and "does not match" in result.stderr
        assert not firmware.exists() and not stamp.exists()
        run(good)
        result = run(work / "nowhere")
        assert result.returncode == 0 and "WARNING" in result.stderr
        assert not firmware.exists() and not stamp.exists()
        run(good)
        subprocess.run([sys.executable, ROOT / "scripts/stage_i915_firmware.py", "--remove", root, stamp], check=True)
        assert not firmware.exists() and not stamp.exists()  # or the next build would think it is there
    print("i915 firmware: PASS")


if __name__ == "__main__":
    main()
