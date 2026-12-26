#!/usr/bin/env python3
"""Signs in to a Git server the way anyOS Studio does it.

A small server on this computer wants a name and a password. The test pushes
and clones through git-sign-in.sh and makes sure that a wrong password, and a
server for which the password was not meant, are refused.
"""
import base64
import http.server
import os
import subprocess
import tempfile
import threading
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parent.parent / "apps/anycode/extension-host/git-sign-in.sh"
NAME, PASSWORD = "ada example", "s3cret = with spaces"


class Server(http.server.BaseHTTPRequestHandler):
    root = ""
    seen = []

    def answer(self):
        given = self.headers.get("Authorization", "")
        Server.seen.append(given)
        if given != "Basic " + base64.b64encode(f"{NAME}:{PASSWORD}".encode()).decode():
            self.send_response(401)
            self.send_header("WWW-Authenticate", 'Basic realm="test"')
            self.send_header("Content-Length", "0")
            self.end_headers()
            return
        path, _, query = self.path.partition("?")
        if self.headers.get("Transfer-Encoding") == "chunked":
            body = b""
            while size := int(self.rfile.readline(), 16):
                body += self.rfile.read(size)
                self.rfile.readline()
            self.rfile.readline()
        else:
            body = self.rfile.read(int(self.headers.get("Content-Length", 0)))
        env = {**os.environ, "GIT_PROJECT_ROOT": self.root, "GIT_HTTP_EXPORT_ALL": "1", "PATH_INFO": path,
               "QUERY_STRING": query, "REQUEST_METHOD": self.command, "REMOTE_USER": "ada",
               "CONTENT_TYPE": self.headers.get("Content-Type", ""), "CONTENT_LENGTH": str(len(body)),
               "HTTP_CONTENT_ENCODING": self.headers.get("Content-Encoding", "")}
        out = subprocess.run(["git", "http-backend"], input=body, env=env, capture_output=True).stdout
        head, _, body = out.partition(b"\r\n\r\n")
        fields = dict(line.split(": ", 1) for line in head.decode().split("\r\n"))
        self.send_response(int(fields.pop("Status", "200").split()[0]))
        for field in fields.items():
            self.send_header(*field)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    do_GET = do_POST = answer

    def log_message(self, *args):
        pass


class SignIn(unittest.TestCase):
    def setUp(self):
        self.folder = tempfile.TemporaryDirectory()
        root = self.folder.name
        # Settings of the user must not play a part.
        self.env = {"PATH": os.environ["PATH"], "HOME": root, "GIT_CONFIG_NOSYSTEM": "1", "LC_ALL": "C"}
        Server.root, Server.seen = root, []
        self.server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Server)
        threading.Thread(target=self.server.serve_forever, daemon=True).start()
        self.address = f"http://127.0.0.1:{self.server.server_port}"
        self.git("init", "-q", "--bare", "-b", "main", "there.git")
        self.git("init", "-q", "-b", "main", "here")
        self.work = os.path.join(root, "here")
        self.git("-c", "user.name=a", "-c", "user.email=a@example.org", "commit", "-q", "--allow-empty", "-m", "first", folder=self.work)
        self.git("remote", "add", "origin", self.address + "/there.git", folder=self.work)

    def tearDown(self):
        self.server.shutdown()
        self.server.server_close()
        self.folder.cleanup()

    def git(self, *args, folder=None):
        subprocess.run(["git", *args], cwd=folder or self.folder.name, env=self.env, check=True, capture_output=True)

    def sign_in(self, *args, server=None, password=PASSWORD, times=1, folder=None):
        return subprocess.run(["sh", str(SCRIPT), server or self.address, *args], cwd=folder or self.work, env=self.env,
                              input=f"{NAME}\n{password}\n" * times, text=True, capture_output=True, timeout=30)

    def test_push_and_clone(self):
        done = self.sign_in("push", "-u", "origin", "HEAD")
        self.assertEqual(done.returncode, 0, done.stderr)
        done = self.sign_in("clone", self.address + "/there.git", "copy", folder=self.folder.name)
        self.assertEqual(done.returncode, 0, done.stderr)
        self.assertTrue(os.path.isdir(os.path.join(self.folder.name, "copy/.git")))
        # Nothing keeps the password.
        for path in Path(self.folder.name).rglob("*"):
            if path.is_file():
                self.assertNotIn(b"s3cret", path.read_bytes(), path)

    def test_wrong_password(self):
        done = self.sign_in("push", "origin", "HEAD", password="wrong")
        self.assertNotEqual(done.returncode, 0)
        self.assertIn(f"Authentication failed for '{self.address}/there.git/'", done.stderr)

    def test_other_server(self):
        done = self.sign_in("push", "origin", "HEAD", server="https://example.org", times=3)
        self.assertNotEqual(done.returncode, 0)
        self.assertIn(f"could not read Username for '{self.address}'", done.stderr)
        self.assertFalse(any(Server.seen), "the password went to another server")


if __name__ == "__main__":
    unittest.main()
