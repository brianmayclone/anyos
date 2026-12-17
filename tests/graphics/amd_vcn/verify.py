"""Check an H.264 sample from host.rs or gpuinfo --encode with an independent decoder."""
import json
import subprocess
import sys

sample = sys.argv[1]
metadata = json.loads(subprocess.check_output([
    "ffprobe", "-v", "error", "-select_streams", "v:0", "-show_entries",
    "stream=codec_name,profile,width,height,color_range,color_space:frame=pict_type,key_frame",
    "-of", "json", sample,
]))
info, = metadata["streams"]
w, h = info["width"], info["height"]
if (w, h) not in [(640, 368), (1920, 1088)]:
    raise ValueError(info)
if (info["codec_name"], info["profile"], info["color_range"], info["color_space"]) != (
    "h264", "Constrained Baseline", "pc", "bt709"
):
    raise ValueError(info)
frames = [(f["pict_type"], f["key_frame"]) for f in metadata["frames"]]
count = 66 if sys.argv[2:] == ["wrap"] else 6
if frames != ([("I", 1)] + [("P", 0)] * (count // 2 - 1)) * 2:
    raise ValueError(frames)
pixels = subprocess.check_output([
    "ffmpeg", "-v", "error", "-xerror", "-i", sample,
    "-f", "rawvideo", "-pix_fmt", "rgb24", "-",
])
if len(pixels) != w*h*3*count:
    raise ValueError(len(pixels))
colors = [(224, 32, 16), (32, 220, 16), (16, 32, 224), (64, 64, 64)]
worst = samples = 0
for frame in range(count):
    for x in range(16, w, 32):
        for y in range(16, h, 32):
            if min(abs(x-k*w//4) for k in (1, 2, 3)) < 8 or abs(y-h//4) < 8:
                continue  # Exclude chroma interpolation at boundaries.
            idx = ((frame*h+y)*w+x)*3
            rgb = pixels[idx:idx+3]
            expected = (255,)*3 if x//64 == frame % (w//64) and y < h//4 else colors[4*x//w]
            err = max(abs(a-b) for a, b in zip(rgb, expected))
            worst = max(worst, err)
            if err > 12:
                raise ValueError((frame, x, y, tuple(rgb), expected))
            samples += 1
print(f"{w}x{h} Constrained Baseline BT.709 full range, {count} frames, 2 IDRs, "
      f"{samples} RGB samples, maximum channel error {worst}/255")
