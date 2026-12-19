"""Verify the assembled AXE tree without executing APKs or using the network."""
import hashlib
from pathlib import Path
import sys
import gzip

def check(root):
    inventory = Path(__file__).with_name("runtime.files").read_text().splitlines()
    entries = (root / "SHA256SUMS").read_text().splitlines()
    assert [entry[66:] for entry in entries] == inventory
    assert len(set(inventory)) == len(inventory)
    for entry in entries:
        digest, name = entry.split("  ", 1)
        path = root / name
        assert path.is_file() and not path.is_symlink() and path.stat().st_size
        with path.open("rb") as f:
            assert hashlib.file_digest(f, "sha256").hexdigest() == digest, name
        if name.endswith(".gz"):
            assert gzip.decompress(path.read_bytes())
        if name.endswith(".apk"):
            assert name == "system/framework/framework-res.apk"
    for name in ("runtime.apex", "system/bin/aegis-probe", "system/app/Aegis/Aegis.apk",
                 "system/app/TwoFas/TwoFas.apk", "store/AXEStore.apk", "store/AXEStore2.apk"):
        assert not (root / name).exists(), name
    print(f"PASS {len(entries)} pinned AXE runtime outputs and notices")


if __name__ == "__main__":
    check(Path(sys.argv[1]))
