"""Offline checks for an image build's network firmware directory."""
import argparse
import hashlib
from pathlib import Path
import runpy
import shutil
import tempfile

ROOT = Path(__file__).resolve().parents[2]
staging = runpy.run_path(str(ROOT / "scripts/stage-rtl8852b-firmware.py"))


def check(directory):
    manifest = ROOT / "drivers/network/wifi.sha256"
    files = dict(entry.split()[::-1] for entry in manifest.read_text().splitlines())
    rtl = "rtw8852b_fw-1.bin"
    files[rtl] = staging["SHA256"]
    assert "LICENCE.iwlwifi_firmware.txt" in files
    assert "LICENCE.rtlwifi_firmware.txt" in files
    assert sum(name.endswith(".ucode") for name in files) == 4
    pnvm = ROOT / "drivers/network/iwl_wifi/pnvm.sha256"
    downloads = dict(entry.split()[::-1] for entry in pnvm.read_text().splitlines())
    assert len(downloads) == 2
    microcode = pnvm.with_name("ucode.sha256")
    downloads.update(entry.split()[::-1] for entry in microcode.read_text().splitlines())
    realtek = ROOT / "drivers/network/wlan/firmware.sha256"
    older = realtek.with_name("rtw88.sha256")
    for manifest_file in (realtek, older):
        downloads.update(entry.split()[::-1] for entry in manifest_file.read_text().splitlines())
    # Exactly these rtw88 files belong to the image.
    assert len(older.read_text().splitlines()) == 4
    assert "iwlwifi-QuZ-a0-hr-b0-77.ucode" in downloads
    files.update(downloads)
    for name, digest in files.items():
        assert hashlib.sha256((directory / name).read_bytes()).hexdigest() == digest, name
    wired = ROOT / "drivers/network/realtek/firmware.sha256"
    ethernet = directory.parent / "ethernet"
    for expected, name in (entry.split() for entry in wired.read_text().splitlines()):
        assert hashlib.sha256((ethernet / name).read_bytes()).hexdigest() == expected, name
    assert (ethernet / "LICENSE.r8169.txt").is_file(), "the files may only go with their notice"
    with tempfile.TemporaryDirectory() as work:
        root = Path(work)
        source = root / "sysroot/System/Drivers/wifi"
        source.mkdir(parents=True)
        (root / "drivers/network").mkdir(parents=True)
        shutil.copy(manifest, root / "drivers/network")
        (root / "drivers/network/iwl_wifi").mkdir()
        shutil.copy(microcode, root / "drivers/network/iwl_wifi")
        shutil.copy(pnvm, root / "drivers/network/iwl_wifi")
        (root / "drivers/network/wlan").mkdir()
        shutil.copy(realtek, root / "drivers/network/wlan")
        shutil.copy(older, root / "drivers/network/wlan")
        (root / "drivers/network/realtek").mkdir()
        (root / "drivers/network/realtek/firmware.sha256").touch()
        for name in files:
            if name in downloads:
                shutil.copy(directory / name, root)
            elif name != rtl:
                shutil.copy(directory / name, source)
        shutil.copy(directory / rtl, root)
        firmware = next(source.glob("*.ucode"))
        stale = root / firmware.name
        stale.write_bytes(b"stale")
        staging["stage"](root / rtl, root)
        assert stale.read_bytes() == firmware.read_bytes()
        assert (root / "LICENCE.iwlwifi_firmware.txt").is_file()
        firmware.write_bytes(b"corrupted")
        try:
            staging["stage"](root / rtl, root)
        except ValueError as error:
            assert firmware.name in str(error)
        else:
            raise AssertionError("corrupted source accepted")
        assert hashlib.sha256(stale.read_bytes()).hexdigest() == files[firmware.name]
    print("PASS network firmware, licenses, stale output and corrupt source")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    check(parser.parse_args().directory)
