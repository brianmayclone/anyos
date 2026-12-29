#!/usr/bin/env python3
"""Check Surf's native tab history after same-document navigation in a fresh guest."""
import argparse
from http.server import BaseHTTPRequestHandler, HTTPServer
from pathlib import Path
import threading
import time

from PIL import Image

from guest_navigation import boot, capture, check, enter, pointer
from common_base import ROOT, overlay


class Fixture(BaseHTTPRequestHandler):
    def do_GET(self):
        if self.path != "/favicon.ico":
            self.server.visits.append(self.path)
        if self.path != "/home":
            self.send_error(404)
            return
        html = """<title>History</title><body style="background:#5b93ab">
            <div id="panel">History</div>
            <div style="position:absolute;left:40px;top:50px;width:150px;height:40px"
                 id="prev">Script Back</div>
            <div style="position:absolute;left:240px;top:50px;width:150px;height:40px"
                 id="next">Script Forward</div>
            <div style="position:absolute;left:440px;top:50px;width:150px;height:40px"
                 id="go">Script Go</div>
            <script>
                const marker = document.getElementById("panel");
                document.getElementById("prev").addEventListener("click", () => history.back());
                document.getElementById("next").addEventListener("click", () => history.forward());
                document.getElementById("go").addEventListener("click", () => history.go(-1));
                const data = {color:"#b97a4e"};
                history.replaceState(data, "", "/results");
                data.color = "#598277";
                const initial = history.state;
                const copied = initial === history.state && initial.color === "#b97a4e";
                initial.color = "#000000";
                history.pushState({color:"#000000"}, "", "/callback");
                const sawCallback = location.pathname === "/callback" && history.state.color === "#000000";
                history.pushState(data, "", "/video");
                data.color = "#000000";
                const independent = sawCallback && copied && history.state.color === "#598277";
                history.state.color = "#000000";
                history.pushState({color:"#724ca8"}, "");
                window.addEventListener("popstate", e => {
                    if (independent && document.getElementById("panel") === marker && history.state === e.state &&
                        e instanceof PopStateEvent && e instanceof Event && e.eventPhase === 2 &&
                        e.currentTarget === window && e.target === window && !e.composed) {
                        document.body.style.backgroundColor = e.state.color;
                    }
                });
            </script>"""
        body = (html + "</body>").encode()
        self.send_response(200)
        self.send_header("Content-Type", "text/html")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)


def exercise(args, port):
    disk = args.output / "guest.qcow2"
    files = [(args.surf, "/Applications/Surf.app/Surf")] if args.surf else []
    overlay(args.base.resolve(), disk, files)
    qmp = str(args.output / "qmp")
    with boot(args, disk, fresh=True, online=True, standard_user=not args.root_only, qmp=qmp) as guest, \
            pointer(guest, qmp) as mouse:
        guest.open_terminal()
        enter(guest, f"/Applications/Surf.app http://10.0.2.2:{port}/home")
        time.sleep(2)
        for name, button, color, states in [
            ("initial", None, (91, 147, 171), (True, False)),
            ("same-url-back", (86, 73), (89, 130, 119), (True, True)),
            ("back", (86, 73), (185, 122, 78), (False, True)),
            ("forward", (122, 73), (89, 130, 119), (True, True)),
            ("same-url-forward", (122, 73), (114, 76, 168), (True, False)),
            ("key-back", "alt-left", (89, 130, 119), (True, True)),
            ("key-forward", "alt-right", (114, 76, 168), (True, False)),
            ("same-url-script-back", (130, 187), (89, 130, 119), (True, True)),
            ("script-back", (130, 187), (185, 122, 78), (False, True)),
            ("script-forward", (330, 187), (89, 130, 119), (True, True)),
            ("script-go", (530, 187), (185, 122, 78), (False, True)),
        ]:
            if isinstance(button, str):
                guest.key(button)
            elif button:
                mouse(button, "left-down", "left-up")
            mouse((480, 360))
            time.sleep(1)
            capture(guest, name)
            frame = Image.open(args.output / f"{name}.png").convert("RGB")
            check(frame.getpixel((340, 300)) == color, f"unexpected document on {name}")
            check(frame.getpixel((850, 600)) == color, f"stale canvas on {name}")
            active = tuple(frame.crop((x-10, 63, x+10, 83)).convert("L").getextrema()[1] > 160
                           for x in (86, 122))
            check(active == states, f"toolbar state on {name}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--base", type=Path, default=ROOT / "current", help="published base directory")
    parser.add_argument("--root-only", action="store_true", help="use a release image without a standard user")
    parser.add_argument("--nvme", action="store_true")
    parser.add_argument("--surf", type=Path)
    parser.add_argument("--qemu", default="qemu-system-x86_64")
    parser.add_argument("--ovmf", default="/usr/share/OVMF/OVMF_CODE_4M.fd")
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    with HTTPServer(("127.0.0.1", 0), Fixture) as server:
        server.visits = []
        threading.Thread(target=server.serve_forever, daemon=True).start()
        try:
            exercise(args, server.server_port)
        finally:
            server.shutdown()
        check(server.visits == ["/home"], "unexpected request during same-document traversal")
        print("PASS replaceState, pushState, native Back and Forward, script back/forward/go, one document request")
