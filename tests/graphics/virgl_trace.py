"""Summarize QEMU VirGL submission traffic for one windowed GL Demo or Forger."""

import argparse
import json
import re
import statistics
from pathlib import Path


def summarize(trace, warmup, count, forger=False):
    # At both normal window resolutions a whole color frame fits
    # in the 2 MiB staging area. Reject multi-stripe reads and extra apps
    # rather than treating each transfer as one completed frame.
    submit = re.compile(r"virtio_gpu_cmd_ctx_submit ctx (\S+), size (\d+)")
    attach = re.compile(r"virtio_gpu_cmd_ctx_res_attach ctx (\S+), res (\S+)")
    width, height = (800, 600) if forger else (520, 460)
    surface = re.compile(
        rf"virtio_gpu_cmd_res_create_3d res (\S+), fmt 0x1, w {width}, h {height}, d 1\b")
    owners = {}
    candidates = set()
    sizes = []
    calls = []
    detached = True
    target = None
    pending = {}
    with trace.open(errors="replace") as data:
        for line in data:
            # Associate each transfer with the owner of the color target.
            # The desktop and other applications can submit in parallel.
            match = attach.search(line)
            if match:
                owners[match[2]] = match[1]
            match = surface.search(line)
            if match:
                candidates.add(match[1])
            match = submit.search(line)
            if match:
                pending.setdefault(match[1], []).append(int(match[2]))
            if "virtio_gpu_cmd_res_back_detach" in line and line.split()[-1] == target:
                detached = True
            if "virtio_gpu_cmd_res_xfer_fromh_3d" not in line:
                continue
            current = line.split()[-1]
            if current not in candidates:
                continue
            if target is None:
                target = current
            batch = pending.get(owners.get(current))
            if current != target or not detached or not batch:
                raise ValueError("Expected one window with one transfer per frame")
            detached = False
            if warmup:
                warmup -= 1
            else:
                sizes.append(sum(batch))
                calls.append(len(batch))
            batch.clear()
            if len(sizes) == count:
                break
    if len(sizes) < count:
        raise ValueError(f"Only {len(sizes)} complete frames after warm-up, need {count}")
    return dict(frames=len(sizes), bytes_per_frame_median=statistics.median(sizes),
                submits_per_frame_median=statistics.median(calls))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("trace", type=Path)
    parser.add_argument("--warmup", type=int, default=30)
    parser.add_argument("--frames", type=int, default=300)
    parser.add_argument("--forger", action="store_true", help="select the 800×600 Forger window")
    args = parser.parse_args()
    if args.warmup < 0 or args.frames < 1:
        parser.error("Choose at least one frame and nonnegative warm-up")
    print(json.dumps(summarize(args.trace, args.warmup, args.frames, args.forger)))
