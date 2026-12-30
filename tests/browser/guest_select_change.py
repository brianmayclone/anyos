#!/usr/bin/env python3
"""Compare native dropdown selection with input/change handlers in Surf."""
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

from PIL import Image

from guest_navigation import boot, capture, check, pointer
from linux_gui import parser

PAGE = """<!doctype html><title>Edition</title>
<style>body{background:#356282}select{width:520px;height:40px}
a{display:block;width:300px;height:90px;background:white}</style>
<select id="edition"><option value="one">North</option><option value="two">East</option>
<option value="three">South</option><option value="four">West</option></select>
<a id="next" href="/unchanged">Continue</a>
<script>
var list=document.getElementById('edition'), prior=false;
%s
function correct(){
    return list.value==='four' && list.selectedIndex===3 &&
        list.selectedOptions[0]===list.options[3] && list.options[3].selected;
}
list.addEventListener('input',function(){prior=correct();});
list.addEventListener('change',function(){
    document.body.style.backgroundColor=prior && correct() ? '#24735c' : '#b83535';
    document.getElementById('next').href='/picked/'+list.value;
});
</script>"""


class Site(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def do_GET(self):
        if self.path == "/favicon.ico":
            self.send_response(204)
            self.end_headers()
            return
        self.server.visits.append(self.path)
        print(self.path, flush=True)
        setup = "" if self.path == "/first" else "list.value='two';"
        body = (PAGE % setup).encode()
        self.send_response(200)
        self.send_header("Content-Type", "text/html")
        self.send_header("Cache-Control", "no-store")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)


def exercise(args, server):
    args.guestfwd = f"tcp:10.0.2.100:80-cmd:nc -N 127.0.0.1 {server.server_port}"
    qmp = str(args.output / "qmp")
    colors = []
    with boot(args, args.image, fresh=True, qmp=qmp, cpus=3) as guest, pointer(guest, qmp) as mouse:
        guest.open_terminal()
        time.sleep(1)
        guest.enter("/Applications/Surf.app http://10.0.2.100/first")
        guest.wait(b"nav done: tab=0 status=200", 20)
        for stage in ("initial", "script"):
            time.sleep(2)
            capture(guest, stage)
            mouse((200, 150), "left-down", "left-up")
            time.sleep(.6)
            mouse((118, 271))
            time.sleep(.5)
            capture(guest, stage + "-hover")
            mouse((118, 271), "left-down", "left-up")
            time.sleep(1)
            capture(guest, stage + "-chosen")
            with Image.open(args.output / f"{stage}-chosen.png") as image:
                color = bytes(image.convert("RGB").getpixel((650, 310))).hex()
            colors.append(color)
            print(stage, color, flush=True)
            mouse((180, 218), "left-down", "left-up")
        time.sleep(2)
    check(server.visits == ["/first", "/picked/four", "/picked/four"], "Wrong target")
    check(colors == ["24735c", "24735c"], "Selection mismatch in input or change")


def main():
    args = parser().parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    with ThreadingHTTPServer(("127.0.0.1", 0), Site) as server:
        server.visits = []
        threading.Thread(target=server.serve_forever, daemon=True).start()
        try:
            exercise(args, server)
        finally:
            server.shutdown()


if __name__ == "__main__":
    main()
