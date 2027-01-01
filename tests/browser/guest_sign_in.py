#!/usr/bin/env python3
"""Sign in at another site and return to a program of this computer.

A service (10.0.2.2, first port) sends its visitor to a sign-in site (second
port) and back. It then leads on to http://localhost/, where the web server of
anyOS plays the program that waits for the answer. All pages make their forms
with scripts, the first one has its button outside of the form."""
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from urllib.parse import parse_qsl, urlsplit
import threading
import time

from guest_navigation import boot, capture, check
from common_base import DISK, overlay
from linux_gui import parser

START = """<!doctype html><title>Start</title><body><script>
const form = document.createElement("form"), button = document.createElement("button");
form.id = "way"; form.hidden = true; form.method = "post"; form.action = "/start";
button.setAttribute("form", "way"); button.name = "intent"; button.value = "other-site"; button.textContent = "Continue";
document.body.append(form, button);
// As React Router: it adds the button itself for browsers that ignore the second argument.
form.addEventListener("submit", event => {
    let knows = false;
    try { new FormData(document.createElement("form"), 0); } catch { knows = true; }
    const data = new FormData(event.target, event.submitter);
    console.log("sign-in form " + knows + " " + JSON.stringify([...data]));
});
setTimeout(() => button.click(), 500);
</script>"""
CHOOSE = """<!doctype html><title>Choose</title><body><script>
const form = document.createElement("form"), field = document.createElement("input");
form.method = "post"; form.action = "/choose"; field.type = "hidden"; field.name = "account"; field.value = "a b&c";
form.append(field); document.body.append(form); form.submit();
</script>"""
ARRIVED = """<!doctype html><title>Arrived</title><body style="background:#189955"><script>
// Surf leaves lines with addresses out of its log.
console.log("sign-in arrived " + (location.host === "localhost" && location.search === "?done=1"));
</script>"""


class Site(BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass

    def answer(self, status, body="", **headers):
        data = body.encode()
        self.send_response(status)
        self.send_header("Content-Type", "text/html")
        self.send_header("Content-Length", str(len(data)))
        for name, value in headers.items():
            self.send_header(name.replace("_", "-"), value)
        self.end_headers()
        self.wfile.write(data)

    def handle_one(self, form):
        server, url = self.server, urlsplit(self.path)
        server.seen.append((server.role, self.command, url.path, form, self.headers.get("Cookie", "")))
        match server.role, self.command, url.path:
            case "service", "GET", "/":
                self.answer(200, START)
            case "service", "POST", "/start":
                self.answer(303, Location=server.other + "/sign-in", Set_Cookie="session=s1; Path=/; HttpOnly; SameSite=Lax")
            case "sign-in", "GET", "/sign-in":
                self.answer(200, CHOOSE, Set_Cookie="visit=v1; Path=/; HttpOnly")
            case "sign-in", "POST", "/choose":
                self.answer(302, Location=server.other + "/callback?" + "code=c1")
            case "service", "GET", "/callback":
                self.answer(302, Location="http://localhost/?done=1", Set_Cookie="member=m1; Path=/; HttpOnly")
            case _:
                self.send_error(404)

    def do_GET(self):
        self.handle_one([])

    def do_POST(self):
        self.handle_one(parse_qsl(self.rfile.read(int(self.headers.get("Content-Length", 0))).decode()))


def main():
    cli = parser()
    cli.add_argument("--surf", type=Path, required=True)
    args = cli.parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    image = args.image.resolve(strict=True)
    check(image.name == DISK, "Expected common base")
    disk, page = args.output / "guest.qcow2", args.output / "index.html"
    page.write_text(ARRIVED)
    overlay(image.parent, disk, [(args.surf.resolve(strict=True), "/Applications/Surf.app/Surf"),
                                 (page, "/Users/Shared/www/index.html")])
    seen = []
    servers = [ThreadingHTTPServer(("127.0.0.1", 0), Site) for _ in range(2)]
    urls = [f"http://10.0.2.2:{server.server_port}" for server in servers]
    for server, role, other in zip(servers, ("service", "sign-in"), reversed(urls)):
        server.role, server.other, server.seen = role, other, seen
        threading.Thread(target=server.serve_forever, daemon=True).start()
    try:
        with boot(args, disk, fresh=True, online=True, qmp=str(args.output / "qmp")) as guest:
            time.sleep(1)
            guest.enter("svc start httpd")
            time.sleep(3)
            guest.enter("touch /System/surf-console")
            guest.enter("/Applications/Surf.app " + urls[0] + "/")
            deadline = time.monotonic() + 60
            while b"sign-in arrived " not in (log := guest.log.read_bytes()) and time.monotonic() < deadline:
                time.sleep(1)
            capture(guest, "arrived")
    finally:
        for server in servers:
            server.shutdown()
    steps = [step for step in seen if step[2] != "/favicon.ico"]
    for step in steps:
        print(*step, flush=True)
    check([step[:4] for step in steps] == [
        ("service", "GET", "/", []),
        ("service", "POST", "/start", [("intent", "other-site")]),
        ("sign-in", "GET", "/sign-in", []),
        ("sign-in", "POST", "/choose", [("account", "a b&c")]),
        ("service", "GET", "/callback", []),
    ], "Unexpected requests")
    check("session=s1" in steps[-1][4], "The service did not recognize its visitor")
    check(b'sign-in form true [["intent","other-site"]]' in log, "Unexpected entries of the form")
    check(b"sign-in arrived true" in log, "The program did not get the answer")
    print("PASS", flush=True)


if __name__ == "__main__":
    main()
