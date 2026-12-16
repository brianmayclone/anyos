#!/usr/bin/env python3
"""Record the entire QEMU guest display in wall time over a local HMP socket."""
import argparse
from pathlib import Path
import signal
import socket
import subprocess
import tempfile
import time


def read_prompt(sock):
    reply = bytearray()
    while not reply.endswith(b"(qemu) "):
        packet = sock.recv(8192)
        if not packet:
            raise ConnectionError("HMP disconnected")
        reply.extend(packet)
    return reply


def capture(sock, path):
    sock.sendall(f"screendump {path}\n".encode())
    reply = read_prompt(sock)
    try:
        with path.open("rb") as frame:
            if frame.readline().strip() != b"P6":
                raise ValueError("QEMU did not supply a PPM image")
            size = tuple(map(int, frame.readline().split()))
            if frame.readline().strip() != b"255":
                raise ValueError("Expected 8-bit RGB")
            rgb = frame.read()
            if len(rgb) != size[0] * size[1] * 3:
                raise ValueError("Truncated display frame")
            return size, rgb
    except FileNotFoundError as error:
        raise RuntimeError(reply.decode(errors="replace")[-256:]) from error
    finally:
        path.unlink(missing_ok=True)


def record(args):
    stopped = False

    def stop(*_):
        nonlocal stopped
        stopped = True

    signal.signal(signal.SIGINT, stop)
    signal.signal(signal.SIGTERM, stop)
    with tempfile.TemporaryDirectory(dir=args.tmp) as folder, socket.socket(socket.AF_UNIX) as sock:
        path = Path(folder).resolve() / "frame.ppm"
        if any(c.isspace() for c in str(path)):
            raise ValueError("HMP capture path must not contain whitespace")
        sock.settimeout(10)
        sock.connect(str(args.monitor))
        read_prompt(sock)
        size, pixels = capture(sock, path)
        width, height = size
        if width % 2 or height % 2:
            raise ValueError("H.264 4:2:0 needs an even display width and height")
        args.output.parent.mkdir(exist_ok=True, parents=True)
        cmd = ["ffmpeg", "-loglevel", "error", "-n", "-f", "rawvideo", "-pix_fmt", "rgb24",
               "-s", f"{width}x{height}", "-r", str(args.fps), "-i", "pipe:0",
               "-an", "-c:v", "libx264", "-threads", "3", "-preset", "veryfast",
               "-crf", "15", "-pix_fmt", "yuv420p", "-movflags", "+faststart", str(args.output)]
        with subprocess.Popen(cmd, stdin=subprocess.PIPE, start_new_session=True) as encoder:
            print(f"Recording {width}x{height} at {args.fps} fps", flush=True)
            start = time.monotonic()
            frames = missed = 0
            limit = round(args.seconds * args.fps) if args.seconds else None
            try:
                while not stopped and (limit is None or frames < limit):
                    due = start + frames / args.fps
                    time.sleep(max(0, due - time.monotonic()))
                    if time.monotonic() >= due + 1 / args.fps:
                        # Keep the actual elapsed time. Never interpolate movement.
                        missed += 1
                    elif frames:
                        current, pixels = capture(sock, path)
                        if current != size:
                            raise ValueError(f"Display changed from {size} to {current}")
                    encoder.stdin.write(pixels)
                    frames += 1
                    if frames % (30 * args.fps) == 0:
                        print(f"{frames / args.fps:.0f}s, {missed} missed samples", flush=True)
            finally:
                encoder.stdin.close()
                status = encoder.wait()
            if status:
                raise RuntimeError(f"ffmpeg failed with exit status {status}")
            print(f"{frames} frames, {missed} missed, {frames / args.fps:.3f}s", flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("monitor", type=Path, help="Unix socket for QEMU's human monitor")
    parser.add_argument("output", type=Path, help="New MP4 file")
    parser.add_argument("--fps", type=int, default=30)
    parser.add_argument("--seconds", type=float, help="Otherwise stop with Ctrl+C")
    parser.add_argument("--tmp", default="/dev/shm", help="Directory for a single frame")
    args = parser.parse_args()
    if args.fps < 1 or (args.seconds is not None and args.seconds * args.fps < 1):
        parser.error("Provide a positive frame rate and duration of at least one frame")
    record(args)
