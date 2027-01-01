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
a,button{display:block;width:300px;height:90px;background:white}
#status{width:200px;height:40px;background:#888}
select:valid ~ #status{background:#138b79}
select:invalid ~ #status{background:#c12345}</style>
<form action="/remaining"><select required name="edition" id="edition">
<option value="one">North</option><option value="two">East</option>
<option value="three">South</option><option value="four">West</option></select>
%s<div id="status"></div></form>
<script>
var list=document.getElementById('edition'), prior=false;
%s
function correct(){
    return list.matches(':valid') && list.checkValidity() && list.value==='four' && list.selectedIndex===3 &&
        list.selectedOptions[0]===list.options[3] && list.options[3].selected;
}
list.addEventListener('input',function(){prior=correct();});
list.addEventListener('change',function(){
    var valid=prior && correct();
    document.body.style.backgroundColor=valid ? '#24735c' : '#b83535';
    if (removeChoice) {
        list.options[3].remove();
        setTimeout(function(){
            if (valid && list.matches(':valid') && list.checkValidity() && list.selectedIndex===0 && list.value==='one')
                document.body.style.backgroundColor='#8651af';
        }, 50);
    } else document.getElementById('next').href='/picked/'+list.value;
});
</script>"""


LATE = """<!doctype html><title>Late options</title>
<style>select{width:520px;height:40px}button{display:block;width:300px;height:90px}</style>
<form action="/filled"><select required id="route" name="r"></select>
<button type="submit">Submit</button></form>
<script>
var menu=document.getElementById('route');
menu.value='x';
setTimeout(function(){
    menu.innerHTML='<option value="a">North</option><option value="b">East</option>';
    var chosen=menu.selectedIndex===0 && menu.value==='a' && menu.matches(':valid');
    document.body.style.backgroundColor=chosen ? '#316779' : '#b83535';
},100);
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
        remove = self.server.visits.count("/picked/four") == 2
        setup = "var removeChoice=" + ("true;" if remove else "false;")
        if self.path != "/first":
            setup += "list.value='two';"
        action = '<button type="submit">Submit</button>' if remove else '<a id="next" href="/unchanged">Continue</a>'
        page = PAGE if self.path != "/first" else PAGE.replace('value="one"', 'value=""')
        body = (LATE if self.path.startswith("/remaining?") else page % (action, setup)).encode()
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
        for stage in ("initial", "script", "removed"):
            time.sleep(2)
            capture(guest, stage)
            with Image.open(args.output / f"{stage}.png") as image:
                before = bytes(image.convert("RGB").getpixel((180, 280))).hex()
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
                after = bytes(image.convert("RGB").getpixel((180, 280))).hex()
            print(stage, "CSS", before, after, flush=True)
            colors.append(color)
            print(stage, color, flush=True)
            check(before == ("c12345" if stage == "initial" else "138b79") and after == "138b79",
                  "Incorrect :valid or :invalid marker")
            mouse((180, 218), "left-down", "left-up")
        time.sleep(2)
        capture(guest, "filled")
        with Image.open(args.output / "filled.png") as image:
            late = bytes(image.convert("RGB").getpixel((650, 310))).hex()
        print("filled", late, flush=True)
        check(late == "316779", "Missing selection after delayed insertion")
        mouse((180, 218), "left-down", "left-up")
        time.sleep(2)
    check(server.visits == ["/first", "/picked/four", "/picked/four", "/remaining?edition=one", "/filled?r=a"],
          "Wrong target")
    check(colors == ["24735c", "24735c", "8651af"], "Selection mismatch after change")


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
