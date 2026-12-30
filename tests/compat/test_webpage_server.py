# SPDX-License-Identifier: MIT
"""Check the local HTTP fixtures used by the WXE browser probes."""
from http.client import HTTPConnection
from http.server import ThreadingHTTPServer
from threading import Thread
import unittest

from webpage_server import Handler


class WebPages(unittest.TestCase):
    def setUp(self):
        self.server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        self.addCleanup(self.server.server_close)
        thread = Thread(target=self.server.serve_forever, args=(.02,))
        thread.start()
        self.addCleanup(thread.join)
        self.addCleanup(self.server.shutdown)

    def request(self, path, status=200, location=None, body=None):
        client = HTTPConnection(*self.server.server_address, timeout=3)
        try:
            client.request("GET" if body is None else "POST", path, body, {"X-Wxe": "ok"})
            response = client.getresponse()
            self.assertEqual(response.status, status)
            self.assertEqual(response.getheader("Location"), location)
            return response.read().decode()
        finally:
            client.close()

    def test_bridge(self):
        start = self.request("/bridge-start")
        self.assertIn("<title>Local start</title>", start)
        self.assertIn("addEventListener('load', () => window.chrome.webview.postMessage('ready')", start)
        self.assertIn("window.chrome.webview.addEventListener('message'", start)
        self.assertIn("if (event.data === 'ping') window.chrome.webview.postMessage('pong')", start)
        self.request("/bridge-hop", 302, "/bridge-target")
        self.assertIn("<title>Local target</title>", self.request("/bridge-target"))
        self.assertIn("<title>Missing</title>", self.request("/bridge-missing", 404))

    def test_webbrowser(self):
        self.assertIn("<title>Start page</title>", self.request("/start"))
        self.assertIn("location='/redirect'", self.request("/leave"))
        self.request("/redirect", 302, "wxe-done:answer?code=7")
        self.assertIn("<title>data ok</title>", self.request("/start", body="data"))


if __name__ == "__main__":
    unittest.main()
