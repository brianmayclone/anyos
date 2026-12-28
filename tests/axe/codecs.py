#!/usr/bin/env python3
"""The AXE packer distinguishes omitted codecs from damaged installations."""
from pathlib import Path
import sys
import tempfile

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "scripts"))
import build_android
import pack_android

CODECS = {
    "aac": ["axe_aac"],
    "aacenc": ["axe_encaac"],
    "amr": ["amrnbdec", "amrnbenc", "amrwbdec", "amrwbenc"],
    "avc": ["avcdec", "avcenc"],
    "hevc": ["hevcdec", "hevcenc"],
}


def expect_invalid_marker(root):
    try:
        list(pack_android.parts(root))
    except SystemExit as error:
        assert "Invalid disabled codec marker" in str(error)
    else:
        raise AssertionError("packed an invalid codec marker")


def check(omitted):
    with tempfile.TemporaryDirectory() as work:
        root = Path(work)
        module = root / "tree/apex/com.android.media.swcodec"
        libs = module / "lib64"
        libs.mkdir(parents=True)
        xml = module / "media_codecs.xml"
        entries = {}
        for codec, names in CODECS.items():
            for name in names:
                lib = libs / f"libcodec2_soft_{name}.so"
                lib.write_bytes(b"test")
                kind = name.removeprefix("axe_").removeprefix("enc").removesuffix("dec").removesuffix("enc")
                role = "encoder" if "enc" in name else "decoder"
                entries[lib] = (codec, f'<MediaCodec name="c2.android.{kind}.{role}"></MediaCodec>\n')
        xml.write_text("".join(line for _, line in entries.values()))
        for codec in omitted:
            build_android.leave_out(root / "tree", codec)
        packed = {path for group in pack_android.parts(root) for _, path in group}
        for lib, (codec, line) in entries.items():
            assert (lib in packed) == (codec not in omitted)
            assert (line in xml.read_text()) == (codec not in omitted)
            marker = lib.with_suffix(".so.disabled")
            assert (marker in packed) == (codec in omitted)
            if marker.exists():
                lib.write_bytes(b"unexpected")
                expect_invalid_marker(root)
                lib.unlink()
                marker.unlink()
                marker.symlink_to("../media_codecs.xml")
                expect_invalid_marker(root)
                marker.unlink()
                marker.touch()


check(["avc", "hevc", "amr"])
check(["aac"])
check(["aacenc"])
check([])
print("Android codec selection: PASS")
