"""Match one AXE WebView window to the service for that launch."""
import re


def _service(log):
    starts = list(re.finditer(rb"spawn: '/System/bin/webview' -> T(\d+)\b", log))
    if len(starts) != 1 or b"[permdialog] entering event loop" in log:
        raise RuntimeError("Expected one service start and no new permission prompt")
    tid = starts[0][1]
    # The serial stream may end mid-status while the guest is running.
    return tid, starts[0].end(), rb"lxe exit: tid=" + tid + rb" parent=\d+ code=(\S+)\s"


def verify_service_exit(log):
    tid, start, pattern = _service(log)
    # Window close and service exit can arrive in either order.
    windows = re.findall(rb"AXE_WINDOW_(READY\b|CLOSED\s+\S+)", log)
    if windows != [b"READY", b"CLOSED 0"]:
        raise RuntimeError("Expected one ready window and one clean close")
    exits = list(re.finditer(pattern, log))
    if len(exits) != 1 or exits[0].start() < start or exits[0][1] != b"0" or b"AXE_WEB_FORCE_STOP" in log:
        raise RuntimeError("Missing or abnormal WebView service exit")
    return int(tid)


def wait_service_exit(guest, offset=0):
    """Call after window close. The service may already have exited."""
    with guest.log.open("rb") as stream:
        stream.seek(offset)
        data = stream.read()
    _, start, pattern = _service(data)
    if not re.search(pattern, data[start:]):
        guest.wait(pattern, 15)
