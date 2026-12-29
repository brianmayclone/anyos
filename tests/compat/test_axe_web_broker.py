import unittest
from http.client import HTTPConnection, parse_headers
from select import select
from socket import create_connection
from threading import Event

from axe_web_broker import (HOST, endpoint, memory_used, verify, verify_headers, verify_module_cycle,
                            verify_modules, verify_revocation, verify_network_roundtrip, _verify_toggle, verify_retry,
                            verify_module_cache)


class BrokerTest(unittest.TestCase):
    def test_guest_memory(self):
        data = (b"Mem:      4162684 KiB   544168 KiB  3618516 KiB\r\n"
                b"Heap:       65504 KiB    48139 KiB    17364 KiB\n"
                b"Swap:      262140 KiB        0 KiB   262140 KiB\n")
        self.assertEqual(memory_used(data), {"Mem": 544168, "Heap": 48139, "Swap": 0})
        self.assertEqual(memory_used(data.replace(b"17364", b"17365"))["Heap"], 48139)
        for bad in (data * 2, data.split(b"Swap:")[0], data.replace(b"17364", b"17363"),
                    data.replace(b"544168", b"544167"), data.replace(b"0 KiB   262140", b"1 KiB   262140")):
            with self.assertRaises(RuntimeError):
                memory_used(bad)

    def test_server(self):
        with endpoint(0) as (requests, port):
            with self.subTest("item"):
                c = HTTPConnection("127.0.0.1", port, timeout=2)
                self.addCleanup(c.close)
                c.request("GET", "/item", headers={"Host": HOST})
                reply = c.getresponse()
                self.assertEqual((reply.status, reply.read()), (200, b"sample"))
                self.assertEqual(requests, [("GET", "/item")])
            for path, headers in (("/other", {}), ("/item", {"Cookie": "x"}),
                                  ("/item", {"Host": "other"})):
                c.request("GET", path, headers={"Host": HOST, **headers})
                reply = c.getresponse()
                self.assertEqual(reply.status, 400)
                reply.read()

    def test_pending_response(self):
        held, release = Event(), Event()

        def pending(stream):
            held.set()
            if release.wait(5):
                stream.write(b"a")

        with endpoint(0, pending=pending) as (requests, port):
            with create_connection(("127.0.0.1", port), timeout=2) as sock:
                # Do not let a buffered header read hide early body bytes from select.
                with sock.makefile("rb", buffering=0) as reply:
                    try:
                        sock.sendall(f"GET /item HTTP/1.0\r\nHost: {HOST}\r\n\r\n".encode())
                        self.assertIn(b" 200 ", reply.readline())
                        self.assertEqual(parse_headers(reply)["Content-Length"], "6")
                        self.assertTrue(held.wait(2))
                        first = reply.read(1)
                        self.assertEqual(first, b"s")
                        self.assertFalse(select([sock], [], [], .1)[0])
                    finally:
                        release.set()
                    self.assertEqual(first + reply.read(), b"sample")
            self.assertEqual(requests, [("GET", "/item")])

    def test_both_required(self):
        for internet in (True, False):
            for granted in (True, False):
                allowed = internet and granted
                log = b"AXE_WEB_INTERNET " + (b"true" if internet else b"false")
                log += b"\nAXE_WEB_ALLOWED " + (b"true" if allowed else b"false")
                log += (b"\nAXE_WEB_REPLY 200\nWEBVIEW_BROKER_OK" if allowed
                        else b"\nAXE_WEB_REPLY 0\nWEBVIEW_BROKER_DENIED")
                value = b"sample" if allowed else b"Rejected"
                log += b' ["' + value + b'","http://' + HOST.encode() + b'/"]'
                calls = [("GET", "/item")] if allowed else []
                verify(log, calls, internet=internet, granted=granted)
                for bad, extra in ((log * 2, []), (log.replace(b"REPLY ", b"REPLY 1"), []),
                                   (log.replace(value, b"wrong"), []), (log.replace(b"ALLOWED", b"OTHER"), []), (log + b" WEBVIEW_FAILED", []),
                                   (log, [("GET", "/item")]), (log.splitlines()[-1], [])):
                    with self.assertRaises(RuntimeError):
                        verify(bad, calls + extra, internet=internet, granted=granted)

    def test_retry(self):
        with endpoint(0, retry=True) as (requests, port):
            c = HTTPConnection("127.0.0.1", port, timeout=2)
            self.addCleanup(c.close)
            for status, body in ((503, b"unavailable"), (200, b"sample")):
                c.request("GET", "/retry", headers={"Host": HOST})
                reply = c.getresponse()
                self.assertEqual((reply.status, reply.read()), (status, body))
        log = b"""AXE_WEB_INTERNET true
spawn: '/System/bin/webview' -> T717
AXE_WINDOW_READY
AXE_WEB_ALLOWED true
AXE_WEB_REPLY 503
AXE_WEB_ALLOWED true
AXE_WEB_REPLY 200
WEBVIEW_BROKER_OK ["503/200/sample","http://10.0.2.2:39483/"]
lxe exit: tid=717 parent=710 code=0 waiter=0
AXE_WINDOW_CLOSED 0"""
        verify_retry(log, requests)
        for bad in (log.replace(b"503/", b""), log.replace(b"REPLY 503", b"REPLY 0"),
                    log.replace(b"ALLOWED true", b"ALLOWED false", 1), log + b"\nAXE_WINDOW_READY",
                    log + b"\nspawn: '/System/bin/webview' -> T718"):
            with self.assertRaises(RuntimeError):
                verify_retry(bad, requests)
        for calls in (requests[:1], requests * 2, [requests[0], ("GET", "/item")]):
            with self.assertRaises(RuntimeError):
                verify_retry(log, calls)

    def test_retry_lifecycle(self):
        start = b"AXE_WEB_INTERNET true\nspawn: '/System/bin/webview' -> T717\nAXE_WINDOW_READY\n"
        end = b"lxe exit: tid=717 parent=710 code=0 waiter=0\n"
        closed = b"AXE_WINDOW_CLOSED 0\n"
        for granted in (True, False):
            calls = [("GET", "/retry")] * 2 if granted else []
            if granted:
                body = b"AXE_WEB_ALLOWED true\nAXE_WEB_REPLY 503\nAXE_WEB_ALLOWED true\nAXE_WEB_REPLY 200\n"
                body += b'WEBVIEW_BROKER_OK ["503/200/sample","http://10.0.2.2:39483/"]\n'
            else:
                body = b"AXE_WEB_ALLOWED false\nAXE_WEB_REPLY 0\n"
                body += b'WEBVIEW_BROKER_DENIED ["Rejected","http://10.0.2.2:39483/"]\n'
            log = start + body
            for suffix in (end + closed, closed + end):
                verify_retry(log + suffix, calls, granted=granted)
            for bad in (closed, end, closed + end * 2, closed + end.replace(b"717", b"7170"),
                        closed + end.replace(b"code=0", b"code=9"), closed + b"AXE_WEB_FORCE_STOP 717\n" + end,
                        closed + b"AXE_WINDOW_CLOSED 1\n" + end, closed.replace(b"0", b"01") + end):
                with self.subTest(granted=granted, suffix=bad), self.assertRaises(RuntimeError):
                    verify_retry(log + bad, calls, granted=granted)

    def test_headers(self):
        with endpoint(0, headers=True) as (requests, port):
            c = HTTPConnection("127.0.0.1", port, timeout=2)
            self.addCleanup(c.close)
            for path, code in (("/plain.js", 200), ("/start", 302), ("/item", 200)):
                c.request("GET", path, headers={"Host": HOST})
                reply = c.getresponse()
                self.assertEqual(reply.status, code)
                body = reply.read()
                if path == "/plain.js":
                    self.assertEqual(reply.getheader("X-Content-Type-Options"), "nosniff")
                    self.assertEqual(reply.getheader("Content-Type"), "text/plain")
                    self.assertIn(b"unexpected", body)
                elif path == "/start":
                    self.assertEqual(reply.getheader("Location"), "/item")
                else:
                    self.assertEqual(body, b"sample")
        log = b"".join(b"AXE_WEB_ALLOWED true\nAXE_WEB_REPLY " + status + b"\n"
                       for status in (b"200", b"302", b"200"))
        log += b'WEBVIEW_HEADERS_OK ["Headers","error","sample","http://10.0.2.2:39483/"]'
        verify_headers(log, requests)
        for bad in (log.replace(b"error", b"load"), log.replace(b"302", b"200"),
                    log.replace(b"true", b"false", 1), log.replace(b"Headers", b"unexpected")):
            with self.assertRaises(RuntimeError):
                verify_headers(bad, requests)
        with self.assertRaises(RuntimeError):
            verify_headers(log, requests[:-1])

    def test_module_redirect(self):
        with endpoint(0, modules=True) as (requests, port):
            c = HTTPConnection("127.0.0.1", port, timeout=2)
            self.addCleanup(c.close)
            for path in ("/js/main.js", "/vendor/main.js", "/vendor/part.js"):
                c.request("GET", path, headers={"Host": HOST})
                reply = c.getresponse()
                body = reply.read()
                if path == "/js/main.js":
                    self.assertEqual(reply.status, 302)
                    self.assertEqual(reply.getheader("Location"), "/vendor/main.js")
                else:
                    self.assertEqual(reply.status, 200)
                    self.assertEqual(reply.getheader("Content-Type"), "application/javascript")
                    self.assertEqual(reply.getheader("X-Content-Type-Options"), "nosniff")
                    self.assertIn(b"'./part.js'" if path.endswith("main.js") else b"part=42", body)
        log = b"AXE_WEB_INTERNET true\nAXE_WINDOW_READY\n"
        log += b"".join(b"AXE_WEB_ALLOWED true\nAXE_WEB_REPLY " + code + b"\n"
                        for code in (b"302", b"200", b"200"))
        log += b'WEBVIEW_MODULES_OK ["module42","module42","load","http://10.0.2.2:39483/"]\nAXE_WINDOW_CLOSED 0'
        verify_modules(log, requests)
        for bad in (log.replace(b"load", b"error"), log.replace(b"302", b"200"),
                    log.replace(b"true", b"false"), log.replace(b"39483/", b"39483/vendor/"),
                    log.replace(b"AXE_WEB_ALLOWED true", b"", 1)):
            with self.assertRaises(RuntimeError):
                verify_modules(bad, requests)
        with self.assertRaises(RuntimeError):
            verify_modules(log, requests[:2] + [("GET", "/js/part.js")])

    def test_module_outage(self):
        outage = Event()
        with endpoint(0, modules=True, outage=outage) as (requests, port):
            c = HTTPConnection("127.0.0.1", port, timeout=2)
            self.addCleanup(c.close)
            for status in (200, 503, 200):
                if status == 503:
                    outage.set()
                else:
                    outage.clear()
                c.request("GET", "/vendor/part.js", headers={"Host": HOST})
                reply = c.getresponse()
                self.assertEqual(reply.status, status)
                self.assertEqual(reply.getheader("Content-Type"), "application/javascript")
                self.assertEqual(reply.read(), b"export const part=42;")
            self.assertEqual(requests, [("GET", "/vendor/part.js")] * 3)

        calls = [("GET", path) for path in ("/js/main.js", "/vendor/main.js", "/vendor/part.js")]
        log = b"AXE_WEB_INTERNET true\nAXE_WINDOW_READY\n"
        log += b"".join(b"AXE_WEB_ALLOWED true\nAXE_WEB_REPLY " + code + b"\n"
                        for code in (b"302", b"200", b"503"))
        log += b'WEBVIEW_MODULES_DENIED ["Modules","Pending","error","http://10.0.2.2:39483/"]\nAXE_WINDOW_CLOSED 0'
        verify_modules(log, calls, unavailable=True)
        for bad in (log.replace(b"503", b"0"), log.replace(b"true", b"false"),
                    log.replace(b"error", b"load"), log.replace(b"Pending", b"module42")):
            with self.assertRaises(RuntimeError):
                verify_modules(bad, calls, unavailable=True)
        with self.assertRaises(RuntimeError):
            verify_modules(log, calls)

    def test_module_cache(self):
        with endpoint(0, modules=True) as (requests, port):
            c = HTTPConnection("127.0.0.1", port, timeout=2)
            self.addCleanup(c.close)
            for path, counter in (("/cache/main.js", b"window.runs++"), ("/cache/part.js", b"window.parts++")):
                c.request("GET", path, headers={"Host": HOST})
                reply = c.getresponse()
                self.assertEqual(reply.status, 200)
                self.assertEqual(reply.getheader("Content-Type"), "application/javascript")
                self.assertIn(counter, reply.read())
        log = b"AXE_WEB_INTERNET true\nspawn: '/System/bin/webview' -> T717\nAXE_WINDOW_READY\n"
        log += b"AXE_WEB_ALLOWED true\nAXE_WEB_REPLY 200\n" * 2
        log += b'WEBVIEW_BROKER_OK ["1/1/1/1/42","http://10.0.2.2:39483/"]\nAXE_WINDOW_CLOSED 0\n'
        log += b"lxe exit: tid=717 parent=710 code=0 waiter=0\n"
        verify_module_cache(log, requests)
        for result in (b"0/1/1/1/42", b"1/0/1/1/42", b"1/1/2/1/42", b"1/1/1/2/42", b"1/1/1/1/0"):
            with self.assertRaises(RuntimeError):
                verify_module_cache(log.replace(b"1/1/1/1/42", result), requests)
        for calls in (requests * 2, requests[:1], requests[::-1]):
            with self.assertRaises(RuntimeError):
                verify_module_cache(log, calls)

    def test_module_cache_denied(self):
        refusal = b"AXE_WEB_ALLOWED false\nAXE_WEB_REPLY 0\n"
        log = b"AXE_WEB_INTERNET true\nspawn: '/System/bin/webview' -> T717\nAXE_WINDOW_READY\n"
        log += refusal * 2 + b'WEBVIEW_BROKER_DENIED ["Rejected","http://10.0.2.2:39483/"]\n'
        log += b"AXE_WINDOW_CLOSED 0\nlxe exit: tid=717 parent=710 code=0 waiter=0\n"
        verify_module_cache(log, [], granted=False)
        for bad in (log.replace(refusal, b"", 1), log.replace(b"Rejected", b"Duplicate"),
                    log.replace(b"code=0", b"code=1"), log.replace(b"false", b"true", 1)):
            with self.assertRaises(RuntimeError):
                verify_module_cache(bad, [], granted=False)
        with self.assertRaises(RuntimeError):
            verify_module_cache(log, [("GET", "/cache/main.js")], granted=False)

    def test_module_cycle(self):
        requests = [("GET", path) for path in ("/js/main.js", "/vendor/main.js", "/vendor/part.js")]
        start = b"spawn: '/System/bin/webview' -> T714 (flat)\n"
        log = start + b"AXE_WEB_INTERNET true\nAXE_WINDOW_READY\n"
        log += b"".join(b"AXE_WEB_ALLOWED true\nAXE_WEB_REPLY " + code + b"\n"
                        for code in (b"302", b"200", b"200"))
        log += b'WEBVIEW_MODULES_OK ["module42","module42","load","http://10.0.2.2:39483/"]\nAXE_WINDOW_CLOSED 0\n'
        end = b"lxe exit: tid=714 parent=712 code=0 waiter=0\n"
        self.assertEqual(verify_module_cycle(log + end, requests), 714)
        for bad in (log, log + end + b"AXE_WEB_FORCE_STOP 714", end + log, start + log + end, log + end * 2, log + end.replace(b"714", b"7140"),
                    log + end.replace(b"code=0", b"code=1"),
                    b"[permdialog] entering event loop\n" + log + end):
            with self.assertRaises(RuntimeError):
                verify_module_cycle(bad, requests)

    def test_network_toggle(self):
        opts = dict(uid=1000, bundle="/Users/test/Test.app", initial_grant=0x6)
        requests = [("GET", path) for path in ("/js/main.js", "/vendor/main.js", "/vendor/part.js")]
        start = b"""authentication complete, uid=1000
spawn: '/Users/test/Test.app' -> T20
AXE_WEB_INTERNET true
spawn: '/System/bin/webview' -> T23
AXE_WINDOW_READY
"""
        end = b"AXE_WINDOW_CLOSED 0\nlxe exit: tid=23 parent=21 code=0 waiter=0\n"
        decision = b"PERM_STORE: uid=1000 app='/Users/test/Test.app' granted=0x4\n"
        before = start + b"".join(b"AXE_WEB_ALLOWED true\nAXE_WEB_REPLY " + code + b"\n"
                                 for code in (b"302", b"200", b"200"))
        before += b'WEBVIEW_MODULES_OK ["module42","module42","load","http://10.0.2.2:39483/"]\n' + decision + end
        after = start + b"AXE_WEB_ALLOWED false\nAXE_WEB_REPLY 0\n"
        after += b'WEBVIEW_MODULES_DENIED ["Modules","Pending","error","http://10.0.2.2:39483/"]\n' + end
        _verify_toggle((before, requests), (after, []), **opts)
        restored = after.replace(end, decision.replace(b"0x4", b"0x6") + end)
        approved = before.replace(decision, b"")
        restore_opts = dict(opts, initial_grant=0x4)
        _verify_toggle((restored, []), (approved, requests), **restore_opts)
        write = b"[exfat-commit] path=/System/users/perm/1000/test~~abc size=28 entry_dirty=true durable=true\n"
        setup = (b"authentication complete, uid=1000\n"
                 b"PERM_NEEDED for '/Users/test/Test.app' (app_id=test~~abc, caps=0x6)\n"
                 + write + b"PERM_STORE: uid=1000 app='test~~abc' granted=0x6\n"
                 b"spawn: '/Users/test/Test.app' -> T20\n")
        withdrawal = before.replace(decision, write + decision)
        restoration = restored.replace(b"PERM_STORE:", write + b"PERM_STORE:")

        def check_series(seed, off=withdrawal, on=restoration):
            return verify_network_roundtrip(seed, (off, requests), (after, []), (on, []),
                                            (approved, requests), uid=1000, bundle="/Users/test/Test.app")

        self.assertEqual(check_series(setup), 0x6)
        for bad in (setup * 2, setup.replace(b"uid=1000", b"uid=10001", 1),
                    setup.replace(b"app_id=test", b"app_id=other"), setup.replace(b"0x6", b"0x4"),
                    setup.replace(b"granted=0x6", b"granted=0x7"), setup.replace(write, b""),
                    setup.replace(b"Test.app", b"Other.app"), setup.replace(b"durable=true", b"durable=false")):
            with self.assertRaises(RuntimeError):
                check_series(bad)
        with self.assertRaises(RuntimeError):
            check_series(setup, off=withdrawal.replace(b"test~~abc", b"test~~abcd"))
        with self.assertRaises(RuntimeError):
            check_series(setup, on=restoration.replace(b"/perm/1000/", b"/perm/1001/"))
        with self.assertRaises(RuntimeError):
            check_series(setup, off=write + before)
        switched = b"identity switched to uid=1001\nspawn: "
        with self.assertRaises(RuntimeError):
            check_series(setup.replace(b"spawn: ", switched, 1))
        with self.assertRaises(RuntimeError):
            check_series(setup, on=restoration.replace(b"spawn: ", switched, 1))
        for bad in (restored.replace(b"0x6", b"0x7"), restored.replace(b"0x6", b"0x4"),
                    restored.replace(b"0x6", b"0x60"), decision + restored):
            with self.assertRaises(RuntimeError):
                _verify_toggle((bad, []), (approved, requests), **restore_opts)
        for bad in (before.replace(decision, b""), before.replace(b"0x4", b"0x6"),
                    before.replace(b"0x4", b"0x0"), before.replace(b"Test.app", b"Other.app")):
            with self.assertRaises(RuntimeError):
                _verify_toggle((bad, requests), (after, []), **opts)
        for bad in (after.replace(b"1000", b"1001"), after + decision, after + b"[permdialog]",
                    after + b"AXE_LOCAL_SAVED", after.replace(b"Test.app", b"Other.app")):
            with self.assertRaises(RuntimeError):
                _verify_toggle((before, requests), (bad, []), **opts)
        with self.assertRaises(RuntimeError):
            _verify_toggle((before, requests), (after, requests[:1]), **opts)

    def test_module_redirect_to_another_port(self):
        with endpoint(0) as (other, target), endpoint(0, modules=True, redirect_port=target) as (requests, port):
            c = HTTPConnection("127.0.0.1", port, timeout=2)
            self.addCleanup(c.close)
            c.request("GET", "/js/main.js", headers={"Host": HOST})
            reply = c.getresponse()
            self.assertEqual(reply.status, 302)
            self.assertEqual(reply.getheader("Location"), f"http://10.0.2.2:{target}/vendor/main.js")
            self.assertEqual(reply.read(), b"")
            log = b"""AXE_WEB_INTERNET true
AXE_WINDOW_READY
AXE_WEB_ALLOWED true
AXE_WEB_REPLY 302
AXE_WEB_ALLOWED true
AXE_WEB_REPLY 0
WEBVIEW_MODULES_DENIED ["Modules","Pending","error","http://10.0.2.2:39483/"]
AXE_WINDOW_CLOSED 0"""
            verify_modules(log, requests, other_requests=other)
            for bad in (log.replace(b"REPLY 0", b"REPLY 200"), log.replace(b"error", b"load"),
                        log.replace(b"ALLOWED true", b"ALLOWED false")):
                with self.assertRaises(RuntimeError):
                    verify_modules(bad, requests, other_requests=other)
            # Even a rejected GET must be visible to the second listener.
            with create_connection(("127.0.0.1", target), timeout=2) as sock:
                sock.sendall(b"GET /vendor/main.js HTTP/1.0\r\n\r\n")
                with sock.makefile("rb") as response:
                    self.assertIn(b" 400 ", response.readline())
                    response.read()
            self.assertEqual(other, [("GET", "/vendor/main.js")])
            with self.assertRaises(RuntimeError):
                verify_modules(log, requests, other_requests=other)

    def test_module_denial(self):
        log = b"""AXE_WEB_INTERNET true
AXE_WINDOW_READY
AXE_WEB_ALLOWED false
AXE_WEB_REPLY 0
WEBVIEW_MODULES_DENIED ["Modules","Pending","error","http://10.0.2.2:39483/"]
AXE_WINDOW_CLOSED 0"""
        verify_modules(log, [], granted=False)
        with self.assertRaises(RuntimeError):
            verify_modules(log, [("GET", "/js/main.js")], granted=False)
        with self.assertRaises(RuntimeError):
            verify_modules(log.replace(b"ALLOWED false", b"ALLOWED true"), [], granted=False)

    def test_withdrawal(self):
        log = b"""PERM_STORE: uid=1000 app='test' granted=0x6
AXE_WEB_INTERNET true
AXE_WINDOW_READY
AXE_WEB_ALLOWED true
AXE_WEB_REPLY 200
WEBVIEW_FIRST_SAMPLE
AXE_WEB_ALLOWED true
PERM_STORE: uid=1000 app='/Users/test/Applications/Test.app' granted=0x4
AXE_WEB_REPLY 0
AXE_WEB_ALLOWED false
AXE_WEB_REPLY 0
WEBVIEW_REVOKED 1
AXE_WINDOW_CLOSED 0"""
        calls = [("GET", "/item")] * 2
        options = dict(uid=1000, bundle="/Users/test/Applications/Test.app", elapsed=.5)
        verify_revocation(log, calls, **options)
        for key, value in (("uid", 1), ("bundle", "/other.app"), ("elapsed", 3)):
            with self.assertRaises(RuntimeError):
                verify_revocation(log, calls, **{**options, key: value})
        for bad in (log.replace(b"0x4", b"0x6"), log.replace(b"0x4", b"0x0"),
                    log.replace(b"false", b"true"), log.replace(b"1000", b"1001", 1),
                    log.replace(b"REPLY 0", b"REPLY 200", 1), log * 2):
            with self.assertRaises(RuntimeError):
                verify_revocation(bad, calls, **options)
        with self.assertRaises(RuntimeError):
            verify_revocation(log, calls * 2, **options)
