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
    log = guest.log.resolve()
    try:
        folder = log.relative_to(Path(__file__).resolve().parents[2] / "build").parent
    except ValueError:
        return
    safe = lambda part: re.sub(r"[^a-zA-Z0-9._ -]", "", part)[:48]
    details = dict(name=safe(folder.name) or "Desktop", group=safe(folder.parts[0]) if folder.parts else "anyOS")
    threading.Thread(target=publish, args=(guest, root, details), daemon=True).start()


def publish(guest, root, details):
    key = secrets.token_hex(10)
    temp = root / (key + ".tmp.png")
    frame = root / (key + ".png")
    status = root / (key + ".json")
    began = time.time()
    try:
        status.write_text(json.dumps(dict(details, started=began)))
        while guest.process.poll() is None and (root / "enabled").is_file():
            status.touch()
            try:
                watching = time.time() - (root / "watching").stat().st_mtime < 6
            except FileNotFoundError:
                watching = False
            if watching and guest.monitor_lock.acquire(blocking=False):
                try:
                    guest.send(f'screendump "{temp}" -f png')
                    if temp.is_file():
                        temp.replace(frame)
                finally:
                    guest.monitor_lock.release()
            time.sleep(0.9)
    except (OSError, RuntimeError, ValueError):
        # A stopped preview must never fail the test it observes.
        pass
    finally:
        temp.unlink(missing_ok=True)
        status.unlink(missing_ok=True)
        frame.unlink(missing_ok=True)
