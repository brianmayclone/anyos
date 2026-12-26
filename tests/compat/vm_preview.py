"""Optional, local-only frame publisher for scripts/vm-live/server.py."""
import hashlib
import json
import os
from pathlib import Path
import re
import secrets
import shutil
import subprocess
import tempfile
import threading
import time


def runtime(checkout=None):
    key = hashlib.sha256(os.fsencode(checkout or Path(__file__).resolve().parents[2])).hexdigest()[:12]
    return Path(os.environ.get("XDG_RUNTIME_DIR", f"/run/user/{os.getuid()}")) / ("anyos-vms-" + key)


def publisher_runtime():
    """Only explicitly named desktops may cross checkout boundaries."""
    root = runtime()
    if (root / "enabled").is_file() or not os.getenv("ANYOS_VM_PREVIEW_LABEL"):
        return root
    checkout = Path(__file__).resolve().parents[2]
    if not (checkout / ".git").is_file() or preview_details(None) is None:
        return root
    try:
        common = Path(subprocess.check_output(
            ["git", "-C", str(checkout), "rev-parse", "--path-format=absolute", "--git-common-dir"],
            stderr=subprocess.DEVNULL, text=True, timeout=2,
            env={k: v for k, v in os.environ.items() if not k.startswith("GIT_")},
        ).strip()).resolve()
    except (OSError, RuntimeError, subprocess.SubprocessError, UnicodeError):
        return root
    return runtime(common.parent) if common.name == ".git" else root


def start(guest):
    root = publisher_runtime()
    if not (root / "enabled").is_file() or os.getenv("ANYOS_VM_PREVIEW") == "0":
        return
    details = preview_details(guest.log)
    if details is None:
        return
    threading.Thread(target=publish, args=(guest, root, details), daemon=True).start()


def preview_details(log):
    """External scratch directories stay private unless the test names its preview."""
    if os.getenv("ANYOS_VM_PREVIEW") == "0":
        return None
    label = os.getenv("ANYOS_VM_PREVIEW_LABEL")
    if label is not None:
        # Test runners use typographic separators between titles and run IDs.
        # Keep the LAN metadata ASCII and validate both components as usual.
        # A slash takes precedence over punctuation inside an existing title.
        if "/" not in label:
            label = label.replace(" · ", "/", 1)
        group, separator, name = label.replace("·", "-").partition("/")
        label = group.rstrip(" ") + separator + name.lstrip(" ")
        if not re.fullmatch(r"[a-zA-Z0-9][a-zA-Z0-9._ -]{0,47}/[a-zA-Z0-9][a-zA-Z0-9._ -]{0,47}", label):
            return None
        return labels(Path(label))
    try:
        folder = Path(log).resolve().relative_to(Path(__file__).resolve().parents[2] / "build").parent
    except (OSError, RuntimeError, ValueError):
        return None
    return labels(folder)


def labels(folder):
    safe = lambda part: re.sub(r"[^a-zA-Z0-9._ -]", "", part)[:48]
    return dict(name=safe(folder.name) or "Desktop", group=safe(folder.parts[0]) if folder.parts else "anyOS")


CAPTURE_INTERVAL = 0.5
FOCUS_INTERVAL = 1 / 15
FOCUS_LEASE = 1.5
# Refresh even a static desktop before the viewer's four-second stale limit.
STATIC_REFRESH = 2.0


def video_available():
    return (os.getenv("ANYOS_VM_VIDEO") != "0" and Path("/dev/nvidiactl").exists()
            and shutil.which("ffmpeg") is not None)


class Video:
    """One bounded H.264 stream per focused publisher, shared by all viewers."""

    def __init__(self, root, key):
        self.work = tempfile.TemporaryDirectory(prefix=key + "-", dir=root)
        self.process = subprocess.Popen([
            "ffmpeg", "-nostdin", "-loglevel", "error", "-f", "image2pipe",
            "-framerate", "15", "-vcodec", "ppm", "-probesize", "32",
            "-analyzeduration", "0", "-i", "pipe:0", "-an", "-pix_fmt", "yuv420p",
            "-filter_threads", "1", "-c:v", "h264_nvenc", "-preset", "p1",
            "-tune", "ull", "-profile:v", "main", "-bf", "0", "-g", "6",
            "-b:v", "6M", "-maxrate", "9M", "-bufsize", "3M",
            "-f", "hls", "-hls_segment_type", "fmp4", "-hls_time", "0.4",
            "-hls_list_size", "3", "-hls_flags", "delete_segments+temp_file",
            "live.m3u8",
        ], cwd=self.work.name, stdin=subprocess.PIPE, stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL)

    def write(self, raw):
        with raw.open("rb") as source:
            shutil.copyfileobj(source, self.process.stdin, 256 * 1024)
        self.process.stdin.flush()

    def close(self):
        self.process.terminate()
        try:
            self.process.wait(timeout=1)
        except subprocess.TimeoutExpired:
            self.process.kill()
            self.process.wait()
        try:
            self.process.stdin.close()
        except BrokenPipeError:
            pass
        self.work.cleanup()


def publish(guest, root, details):
    key = secrets.token_hex(10)
    temp = root / (key + ".tmp.png")
    frame = root / (key + ".png")
    status = root / (key + ".json")
    focus = root / (key + ".focus")
    raw = root / (key + ".tmp.ppm")
    jpeg = root / (key + ".jpg")
    try:
        from PIL import Image
    except ImportError:
        Image = None
    video = None
    can_encode = Image is not None and video_available()
    began = time.time()
    previous = None
    published = 0.0
    try:
        status.write_text(json.dumps(dict(details, started=began)))
        while guest.process.poll() is None and (root / "enabled").is_file():
            started = time.monotonic()
            status.touch()
            try:
                watching = time.time() - (root / "watching").stat().st_mtime < 6
            except FileNotFoundError:
                watching = False
            interval = CAPTURE_INTERVAL
            if watching:
                try:
                    if 0 <= time.time() - focus.stat().st_mtime < FOCUS_LEASE:
                        interval = FOCUS_INTERVAL
                except FileNotFoundError:
                    pass
            if video and (not watching or interval != FOCUS_INTERVAL or Image is None):
                video.close()
                video = None
            if watching and guest.monitor_lock.acquire(blocking=False):
                try:
                    fast = interval == FOCUS_INTERVAL and Image is not None
                    # QEMU holds the machine while it writes a picture. For a
                    # PNG that takes up to 100 ms, so it only gets the pixels.
                    if Image is not None:
                        guest.send(f'screendump "{raw}"')
                    else:
                        guest.send(f'screendump "{temp}" -f png')
                finally:
                    guest.monitor_lock.release()
                if not fast and Image is not None:
                    try:
                        with Image.open(raw, formats=["PPM"]) as image:
                            image.save(temp, "PNG", compress_level=1)
                    except (OSError, ValueError):
                        Image = None
                        temp.unlink(missing_ok=True)
                    finally:
                        raw.unlink(missing_ok=True)
                # Avoid compressing a full desktop inside the monitor lock.
                # A missing encoder or failed PPM capture falls back to PNG.
                if fast:
                    try:
                        if can_encode:
                            try:
                                if not video:
                                    video = Video(root, key)
                                video.write(raw)
                            except OSError:
                                if video:
                                    video.close()
                                    video = None
                                can_encode = False
                        if not video or started - published >= CAPTURE_INTERVAL:
                            with Image.open(raw, formats=["PPM"]) as image:
                                image.save(temp, "JPEG", quality=90, subsampling=0)
                    except (OSError, ValueError):
                        Image = None
                        temp.unlink(missing_ok=True)
                    finally:
                        raw.unlink(missing_ok=True)
                if temp.is_file():
                    # Preserve the frame URL on identical captures. Only hold
                    # the monitor lock for the actual QEMU command.
                    current = temp.read_bytes()
                    if current != previous or started - published >= STATIC_REFRESH:
                        temp.replace(jpeg if fast else frame)
                        previous = current
                        published = started
                    else:
                        temp.unlink()
                if interval == FOCUS_INTERVAL and not fast:
                    interval = CAPTURE_INTERVAL
                elif fast:
                    # Back off on slow hosts. Keep the JPEG fallback below 8 Hz.
                    interval = min(CAPTURE_INTERVAL, max(
                        interval if video else .125, (time.monotonic() - started) * 2))
            # No catch-up bursts after a slow capture or a busy monitor.
            elapsed = time.monotonic() - started
            time.sleep(interval - elapsed if elapsed < interval else interval)
    except (OSError, RuntimeError, ValueError):
        # A stopped preview must never fail the test it observes.
        pass
    finally:
        if video:
            video.close()
        temp.unlink(missing_ok=True)
        status.unlink(missing_ok=True)
        focus.unlink(missing_ok=True)
        raw.unlink(missing_ok=True)
        jpeg.unlink(missing_ok=True)
        frame.unlink(missing_ok=True)


def standalone_monitor(command):
    """Add a private, independent HMP channel before launching a test guest.

    Pass the returned callback the Popen object and the guest's serial log.
    The dashboard only receives frames. It has no access to the channel.
    """
    import socket

    root = publisher_runtime()
    if not (root / "enabled").is_file() or os.getenv("ANYOS_VM_PREVIEW") == "0":
        return lambda process, log: None
    try:
        work = tempfile.TemporaryDirectory(dir=root)
    except OSError:
        return lambda process, log: None
    path = str(Path(work.name) / "preview")
    if len(os.fsencode(path)) >= 108 or "," in path:
        work.cleanup()
        return lambda process, log: None
    command.extend(["-monitor", f"unix:{path},server=on,wait=off"])

    def attach(process, log):
        def worker():
            if __package__:
                from .run import Guest
            else:
                from run import Guest
            with work, socket.socket(socket.AF_UNIX) as sock:
                sock.settimeout(4)
                for _ in range(150):
                    if process.poll() is not None:
                        return
                    try:
                        sock.connect(path)
                        break
                    except (FileNotFoundError, ConnectionRefusedError):
                        time.sleep(.1)
                else:
                    return
                try:
                    guest = Guest(process, sock, Path(log), False)
                    details = preview_details(guest.log)
                    if details is not None:
                        publish(guest, root, details)
                except (OSError, RuntimeError, ValueError):
                    pass
        threading.Thread(target=worker, daemon=True).start()
    return attach
