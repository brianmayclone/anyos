"""Loopback fixture for tests/axe/webview/Broker.java in a disposable guest."""
from contextlib import contextmanager
from http.server import BaseHTTPRequestHandler, HTTPServer
from threading import Thread
import re

from axe_web_service import verify_service_exit, wait_service_exit

PORT = 39483
HOST = f"10.0.2.2:{PORT}"


@contextmanager
def endpoint(port=PORT, *, headers=False, pending=None, modules=False, redirect_port=None, outage=None, retry=False):
    requests = []

    class Item(BaseHTTPRequestHandler):
        def log_message(self, *args):
            pass

        def do_GET(self):
            requests.append((self.command, self.path))
            if (self.headers.get("Host") != HOST or "Cookie" in self.headers
                    or "Authorization" in self.headers):
                self.send_error(400)
                return
            mime = "text/plain"
            if modules and self.path == "/js/main.js":
                body = b""
                self.send_response(302)
                origin = "" if redirect_port is None else f"http://10.0.2.2:{redirect_port}"
                self.send_header("Location", origin + "/vendor/main.js")
            elif modules and self.path in ("/cache/main.js", "/cache/part.js"):
                mime = "application/javascript"
                body = (b"import {part} from './part.js';window.runs++;window.result=part+1;"
                        if self.path == "/cache/main.js" else b"window.parts++;export const part=41;")
                self.send_response(200)
            elif modules and self.path in ("/vendor/main.js", "/vendor/part.js"):
                mime = "application/javascript"
                body = (b"import {part} from './part.js';document.title='module'+part;"
                        b"document.querySelector('p').textContent=document.title;"
                        if self.path == "/vendor/main.js" else b"export const part=42;")
                # Keep the JS bytes identical. Only the HTTP status changes.
                unavailable = self.path == "/vendor/part.js" and outage is not None and outage.is_set()
                self.send_response(503 if unavailable else 200)
                self.send_header("X-Content-Type-Options", "nosniff")
            elif retry and self.path == "/retry":
                first = requests.count(("GET", "/retry")) == 1
                body = b"unavailable" if first else b"sample"
                self.send_response(503 if first else 200)
            elif self.path == "/item":
                body = b"sample"
                self.send_response(200)
            elif headers and self.path == "/start":
                body = b""
                self.send_response(302)
                self.send_header("Location", "/item")
            elif headers and self.path == "/plain.js":
                body = b"document.title='unexpected'"
                self.send_response(200)
                self.send_header("X-Content-Type-Options", "nosniff")
            else:
                self.send_error(400)
                return
            self.send_header("Content-Type", mime)
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            if pending is not None and self.path == "/item":
                self.wfile.write(body[:1])
                self.wfile.flush()
                try:
                    pending(self.wfile)
                    self.wfile.write(body[2:])
                except (BrokenPipeError, ConnectionResetError):
                    pass
            else:
                self.wfile.write(body)

        def do_POST(self):
            requests.append((self.command, self.path))
            self.send_error(405)

        do_HEAD = do_POST

    with HTTPServer(("127.0.0.1", port), Item) as server:
        thread = Thread(target=server.serve_forever, args=(.05,), daemon=True)
        thread.start()
        try:
            yield requests, server.server_port
        finally:
            server.shutdown()
            thread.join()


def verify(log, requests, *, internet, granted):
    """Use only the log slice for this launch, including the launcher markers."""
    allowed = internet and granted
    marker = b"WEBVIEW_BROKER_OK" if allowed else b"WEBVIEW_BROKER_DENIED"
    value = b"sample" if allowed else b"Rejected"
    marker += b' ["' + value + b'","http://' + HOST.encode() + b'/"]'
    replies = b"AXE_WEB_REPLY 200" if allowed else b"AXE_WEB_REPLY 0"
    declaration = b"AXE_WEB_INTERNET " + (b"true" if internet else b"false")
    decision = b"AXE_WEB_ALLOWED " + (b"true" if allowed else b"false")
    for prefix, expected in ((b"AXE_WEB_INTERNET ", declaration), (b"AXE_WEB_ALLOWED ", decision),
                             (b"AXE_WEB_REPLY ", replies),
                             (b"WEBVIEW_BROKER_", marker)):
        if log.count(prefix) != 1 or not re.search(re.escape(expected) + rb"(?=\s|$)", log):
            raise RuntimeError(f"Expected one {expected!r}")
    if b"WEBVIEW_FAILED" in log or requests != ([("GET", "/item")] if allowed else []):
        raise RuntimeError("Unexpected broker traffic or DOM result")


def verify_retry(log, requests, *, granted=True):
    """Only the script retries. The broker must expose both HTTP responses."""
    verify_service_exit(log)
    if not granted:
        verify(log, requests, internet=True, granted=False)
        return
    if requests != [("GET", "/retry")] * 2:
        raise RuntimeError("Expected exactly two fetches of the same URL")
    if re.findall(rb"AXE_WEB_((?:ALLOWED|REPLY) \S+)", log) != [
            b"ALLOWED true", b"REPLY 503", b"ALLOWED true", b"REPLY 200"]:
        raise RuntimeError("Expected separately approved 503 and 200 responses")
    marker = b'WEBVIEW_BROKER_OK ["503/200/sample","http://' + HOST.encode() + b'/"]'
    for token in (b"AXE_WEB_INTERNET true", b"WEBVIEW_BROKER_", marker):
        if log.count(token) != 1 or b"WEBVIEW_FAILED" in log:
            raise RuntimeError(f"Expected one {token!r} in the retry launch")


def verify_headers(log, requests):
    if requests != [("GET", "/plain.js"), ("GET", "/start"), ("GET", "/item")]:
        raise RuntimeError("Unexpected requests for the script or redirect")
    if re.findall(rb"AXE_WEB_((?:ALLOWED|REPLY) \S+)", log) != [
            b"ALLOWED true", b"REPLY 200", b"ALLOWED true", b"REPLY 302", b"ALLOWED true", b"REPLY 200"]:
        raise RuntimeError("Each hop needs a separate permission check and reply")
    marker = b'WEBVIEW_HEADERS_OK ["Headers","error","sample","http://' + HOST.encode() + b'/"]'
    if log.count(marker) != 1 or b"WEBVIEW_FAILED" in log:
        raise RuntimeError("Unexpected script or fetch result")


def verify_modules(log, requests, *, granted=True, other_requests=None, unavailable=False):
    """Check a single launch, including the initial run without a bundle grant."""
    redirected = other_requests is not None
    if unavailable and (not granted or redirected):
        raise ValueError("A module outage requires an approved same-origin request")
    if redirected and (not granted or other_requests):
        raise RuntimeError("Expected a granted launch with no traffic to the second port")
    if redirected:
        paths, statuses = ["/js/main.js"], [b"302", b"0"]
    elif granted:
        paths = ["/js/main.js", "/vendor/main.js", "/vendor/part.js"]
        statuses = [b"302", b"200", b"503" if unavailable else b"200"]
    else:
        paths, statuses = [], [b"0"]
    if requests != [("GET", path) for path in paths]:
        raise RuntimeError("Unexpected module request or import base")
    allowed = b"ALLOWED true" if granted else b"ALLOWED false"
    expected = [event for code in statuses for event in (allowed, b"REPLY " + code)]
    if re.findall(rb"AXE_WEB_((?:ALLOWED|REPLY) \S+)", log) != expected:
        raise RuntimeError("Missing permission decision or wrong module response")
    loaded = granted and not redirected and not unavailable
    marker = (b'WEBVIEW_MODULES_OK ["module42","module42","load","http://' if loaded else
              b'WEBVIEW_MODULES_DENIED ["Modules","Pending","error","http://')
    marker += HOST.encode() + b'/"]'
    for token in (marker, b"WEBVIEW_MODULES_", b"AXE_WEB_INTERNET true",
                  b"AXE_WINDOW_READY", b"AXE_WINDOW_CLOSED 0"):
        if log.count(token) != 1 or b"WEBVIEW_FAILED" in log:
            raise RuntimeError(f"Unexpected module result, expected one {token!r}")


def verify_revocation(log, requests, *, uid, bundle, elapsed):
    """Check one already-approved launch. The host held the final response open."""
    match = re.search(rb"WEBVIEW_REVOKED (\d+)\b", log)
    if not match or b"WEBVIEW_FAILED" in log:
        raise RuntimeError("Missing DOM refusal after revocation")
    samples = int(match[1])
    if not 1 <= samples < len(requests) or requests != [("GET", "/item")] * (samples + 1):
        raise RuntimeError("Expected successful requests and one interrupted request")
    events = re.findall(rb"AXE_WEB_((?:ALLOWED|REPLY) \S+)|PERM_STORE: uid=\d+ [^\r\n]*?granted=(0x[0-9a-f]+)", log)
    grants = re.findall(rb"PERM_STORE: uid=(\d+) app='([^']+)' granted=(0x[0-9a-f]+)", log)
    if (len(grants) != 2 or grants[0][0] != str(uid).encode()
            or grants[1][:2] != (grants[0][0], bundle.encode())):
        raise RuntimeError("Expected two decisions for the same bundle and user")
    if not 0 < elapsed < 2.5:
        raise RuntimeError("Cannot exclude the three-second TCP read timeout")
    before, after = (int(grant, 16) for _, _, grant in grants)
    if not before & 2 or after != before & ~2:
        raise RuntimeError("Only the network grant should change")
    expected = [grants[0][2]] + [b"ALLOWED true", b"REPLY 200"] * samples
    expected += [b"ALLOWED true", grants[1][2], b"REPLY 0", b"ALLOWED false", b"REPLY 0"]
    if [value or grant for value, grant in events] != expected:
        raise RuntimeError("Expected withdrawal during the last response and refusal on retry")
    for marker in (b"AXE_WEB_INTERNET true", b"AXE_WINDOW_READY", b"AXE_WINDOW_CLOSED 0", b"WEBVIEW_FIRST_SAMPLE"):
        if log.count(marker) != 1:
            raise RuntimeError(f"Expected one {marker!r}")


def verify_module_cycle(log, requests, *, granted=True, unavailable=False):
    """Match the native service exit to the service started in this cycle."""
    verify_modules(log, requests, granted=granted, unavailable=unavailable)
    return verify_service_exit(log)


def verify_module_cache(log, requests, *, granted=True):
    """Two load events, one evaluation per module, one GET per URL."""
    if granted:
        calls = [("GET", "/cache/main.js"), ("GET", "/cache/part.js")]
        exchange = [b"ALLOWED true", b"REPLY 200"]
        marker = b'WEBVIEW_BROKER_OK ["1/1/1/1/42","http://'
    else:
        calls = []
        exchange = [b"ALLOWED false", b"REPLY 0"]
        marker = b'WEBVIEW_BROKER_DENIED ["Rejected","http://'
    if requests != calls:
        raise RuntimeError("Unexpected module request sequence")
    if re.findall(rb"AXE_WEB_((?:ALLOWED|REPLY) \S+)", log) != exchange * 2:
        raise RuntimeError("Expected two module decisions and replies")
    marker += HOST.encode() + b'/"]'
    for token in (b"AXE_WEB_INTERNET true", b"WEBVIEW_BROKER_", marker):
        if log.count(token) != 1 or b"WEBVIEW_FAILED" in log:
            raise RuntimeError(f"Expected one {token!r} in the module cache launch")
    verify_service_exit(log)


def _signed_in(log, uid):
    accounts = re.findall(rb"(?:authentication complete, uid=|identity switched to uid=)(\d+)\b", log)
    return bool(accounts) and accounts[-1] == str(uid).encode()


def verify_network_roundtrip(setup, withdrawal, denied, restoration, approved, *, uid, bundle):
    """Bind the permission dialog's app ID to the same settings file on both boots."""
    prompt = rb"PERM_NEEDED for '" + re.escape(bundle.encode()) + rb"' \(app_id=([^,\s/]+),"
    prompts = list(re.finditer(prompt, setup))
    if len(prompts) != 1:
        raise RuntimeError("Expected one setup prompt for this bundle")
    prompt = prompts[0]
    key = prompt[1]
    store = f"PERM_STORE: uid={uid} app='".encode() + re.escape(key) + rb"' granted=(0x[0-9a-f]+)\s"
    grant = re.search(store, setup)
    launch = b"spawn: '" + bundle.encode() + b"' -> T"
    commit = f"[exfat-commit] path=/System/users/perm/{uid}/".encode() + key + b" size="
    if (not grant or setup.count(b"PERM_STORE:") != 1 or setup.count(launch) != 1
            or not _signed_in(setup[:prompt.start()], uid) or not _signed_in(setup[:setup.index(launch)], uid)
            or not prompt.end() < grant.start() < setup.index(launch)):
        raise RuntimeError("Missing or mismatched setup grant")
    initial = int(grant[1], 16)
    if not initial & 2:
        raise RuntimeError("Expected network access at setup")
    _verify_toggle(withdrawal, denied, uid=uid, bundle=bundle, initial_grant=initial)
    _verify_toggle(restoration, approved, uid=uid, bundle=bundle, initial_grant=initial & ~2)
    write = re.escape(commit) + rb"[1-9]\d* [^\r\n]*\bdurable=true\b"
    for log, start in ((setup, prompt.end()), (withdrawal[0], withdrawal[0].index(b"WEBVIEW_MODULES_OK")),
                       (restoration[0], restoration[0].index(b"WEBVIEW_MODULES_DENIED"))):
        if not re.search(write, log[start:log.index(b"PERM_STORE:")]):
            raise RuntimeError("Missing durable write for the same permission file")
    return initial


def _verify_toggle(before, after, *, uid, bundle, initial_grant):
    """Two cold boots, each with a fresh request list and one installed app launch."""
    enabled = bool(initial_grant & 2)
    for (log, requests), granted in ((before, enabled), (after, not enabled)):
        verify_module_cycle(log, requests, granted=granted)
        launch = b"spawn: '" + bundle.encode() + b"' -> T"
        if (log.count(launch) != 1 or not _signed_in(log[:log.index(launch)], uid)
                or log.index(launch) >= log.index(b"AXE_WEB_INTERNET true")):
            raise RuntimeError("Unexpected account or bundle launch")
        if b"[permdialog]" in log or b"AXE_LOCAL_SAVED" in log:
            raise RuntimeError("Unexpected prompt or reinstall")
    log = before[0]
    marker = b"WEBVIEW_MODULES_OK" if enabled else b"WEBVIEW_MODULES_DENIED"
    decision = f"PERM_STORE: uid={uid} app='{bundle}' granted={initial_grant ^ 2:#x}".encode()
    if (log.count(b"PERM_STORE:") != 1 or not re.search(re.escape(decision) + rb"\s", log)
            or not log.index(marker) < log.index(decision) < log.index(b"AXE_WINDOW_CLOSED")
            or b"PERM_STORE:" in after[0]):
        raise RuntimeError("Expected one network toggle before reboot")


def memory_used(output):
    """Used KiB from the guest's English free output, including system caches."""
    used = {}
    for label in (b"Mem", b"Heap", b"Swap"):
        rows = re.findall(rb"^" + label + rb":[ \t]+(\d+) KiB[ \t]+(\d+) KiB[ \t]+(\d+) KiB\r?$",
                          output, re.MULTILINE)
        if len(rows) != 1:
            raise RuntimeError(f"Expected one {label!r} row")
        total, allocated, remaining = map(int, rows[0])
        # Heap byte counters are independently rounded down to KiB.
        if total - allocated - remaining not in ((0, 1) if label == b"Heap" else (0,)):
            raise RuntimeError(f"Inconsistent {label!r} row")
        used[label.decode()] = allocated
    return used


def repeat_modules(guest, qmp, requests, count=10, *, memory=False):
    """Run the already installed Modules activity from a focused terminal."""
    import time
    from axe_store import Store
    from qmp_mouse import pointer

    def sample(label):
        # Skip any terminal completion left by the preceding launcher.
        guest.offset = guest.log.stat().st_size
        print("Guest used KiB", label, memory_used(guest.command("free")), flush=True)

    if memory:
        sample("before")
    for cycle in range(1, count + 1):
        offset = guest.log.stat().st_size
        first = len(requests)
        guest.enter("axe launch org.anyos.test.webview")
        guest.wait(rb"AXE_WINDOW_READY|AXE_START_FAILED|\[permdialog\] entering event loop", 90)
        with guest.log.open("rb") as stream:
            stream.seek(offset)
            data = stream.read()
            if b"AXE_WINDOW_READY" not in data:
                raise RuntimeError(f"Launch {cycle} failed or requested approval")
            if b"WEBVIEW_MODULES_" not in data:
                guest.wait(rb"WEBVIEW_MODULES_|WEBVIEW_FAILED", 45)
            time.sleep(1)
            guest.screenshot(f"modules-{cycle}")
            with pointer(guest, qmp) as mouse:
                Store(guest, mouse).close()
            wait_service_exit(guest, offset)
            time.sleep(1)
            stream.seek(offset)
            tid = verify_module_cycle(stream.read(), requests[first:])
            print("PASS module cycle", cycle, "service", tid, requests[first:], flush=True)
        if memory:
            sample(cycle)
    if memory:
        time.sleep(10)
        sample("idle")
