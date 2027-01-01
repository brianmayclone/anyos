# SPDX-License-Identifier: MIT
"""Generate larger HEVC inputs and CPU reference frames for video integration tests."""
import argparse
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory

from video_samples import open_gop, raw_frames, read_sample


def generate(directory: Path, picture_reference=None):
    directory.mkdir(parents=True, exist_ok=True)
    cases = (("large8", "Main", "yuv420p", 320, 192),
             ("large10", "Main 10", "yuv420p10le", 320, 192))
    hd = (("hd8", "Main", "yuv420p", 1920, 1080),)
    with TemporaryDirectory(dir=directory) as tmp:
        work = Path(tmp)
        files = open_gop(work, cases=cases, planar_only=False)
        files.extend(open_gop(work, cases=hd, planar_only=True))
        for name, profile, pixels in (("still8", "Main", "yuv420p"),
                                      ("still10", "Main 10", "yuv420p10le")):
            # Encode multiple pictures so x265 uses Main/Main10, not Main Still Picture.
            clip = work / f"{name}.mp4"
            subprocess.run([
                "ffmpeg", "-nostdin", "-v", "error", "-filter_threads", "1",
                "-f", "lavfi", "-i", "testsrc2=size=320x192:rate=5", "-frames:v", "3",
                "-c:v", "libx265", "-threads", "1", "-pix_fmt", pixels,
                "-profile:v", profile.lower().replace(" ", ""), "-tag:v", "hvc1",
                "-x265-params", "repeat-headers=0:pools=none:frame-threads=1:wpp=0:log-level=error",
                clip,
            ], check=True)
            _, _, cfg, sample, idr = read_sample(clip, profile, pixels, "320x192", "hvc1", False)
            frame_bytes = 320 * 192 * 3 // 2 * (2 if pixels == "yuv420p10le" else 1)
            if picture_reference is not None:
                (directory / f"{name}.picture").write_bytes(picture_reference(clip))
            first = raw_frames(clip, pixels, 3, frame_bytes)[0]
            fmt = "p010le" if pixels == "yuv420p10le" else "nv12"
            tight = raw_frames(clip, fmt, 3, frame_bytes)[0]
            for suffix, data in (("cfg", cfg), ("nal", sample), ("idr", idr),
                                 ("yuv", first), ("tight", tight)):
                path = clip.with_suffix("." + suffix)
                path.write_bytes(data)
                files.append((path, "/System/bin/" + path.name))
        return [(path.replace(directory / path.name), target) for path, target in files]


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    generate(parser.parse_args().directory)
