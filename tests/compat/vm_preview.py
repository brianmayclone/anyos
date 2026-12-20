"""Optional, local-only frame publisher for scripts/vm-live/server.py."""
import hashlib
import json
import os
from pathlib import Path
import re
import secrets
import threading
import time


def runtime():
    key = hashlib.sha256(os.fsencode(Path(__file__).resolve().parents[2])).hexdigest()[:12]
    return Path(os.environ.get("XDG_RUNTIME_DIR", f"/run/user/{os.getuid()}")) / ("anyos-vms-" + key)


def start(guest):
    root = runtime()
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
        group, separator, name = label.partition("/")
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
# Refresh even a static desktop before the viewer's four-second stale limit.
STATIC_REFRESH = 2.0


def publish(guest, root, details):
    key = secrets.token_hex(10)
    temp = root / (key + ".tmp.png")
    frame = root / (key + ".png")
    status = root / (key + ".json")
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
            if watching and guest.monitor_lock.acquire(blocking=False):
                try:
                    guest.send(f'screendump "{temp}" -f png')
                finally:
                    guest.monitor_lock.release()
                if temp.is_file():
                    # Preserve the frame URL on identical captures. Only hold
                    # the monitor lock for the actual QEMU command.
                    current = temp.read_bytes()
                    if current != previous or started - published >= STATIC_REFRESH:
                        temp.replace(frame)
                        previous = current
                        published = started
                    else:
                        temp.unlink()
            # No catch-up bursts after a slow capture or a busy monitor.
            elapsed = time.monotonic() - started
            time.sleep(CAPTURE_INTERVAL - elapsed if elapsed < CAPTURE_INTERVAL else CAPTURE_INTERVAL)
    except (OSError, RuntimeError, ValueError):
        # A stopped preview must never fail the test it observes.
        pass
    finally:
        temp.unlink(missing_ok=True)
        status.unlink(missing_ok=True)
        frame.unlink(missing_ok=True)


def standalone_monitor(command):
    """Add a private, independent HMP channel before launching a test guest.

    Pass the returned callback the Popen object and the guest's serial log.
    The dashboard only receives frames. It has no access to the channel.
    """
    import socket
    import tempfile

    root = runtime()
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
