#!/usr/bin/env python3
"""Check pattern validation, then correct a required field in Surf without refocusing."""
from http.server import BaseHTTPRequestHandler
import time

from PIL import Image

from guest_callback_history import run_fixture
from guest_navigation import boot, capture, check, pointer

PAGE = b"""<!doctype html><title>Required field</title>
<style>body{background:#424242}button,input{display:block;width:300px;height:80px}</style>
<form action="/accepted">
<button type="submit">Submit</button>
<input id="field" name="q" required>
</form>
<form id="patterns" action="/unexpected">
<input id="empty" pattern="">
<input id="addresses" type="email" multiple pattern="[a-z]+@example[.]test">
</form>
<script>
var field = document.getElementById('field'), failures = 0, submitted = 0;
document.querySelector('form').addEventListener('submit', function () { submitted++; });
field.addEventListener('invalid', function (e) {
    failures++;
    var expected = e.target === field && e.cancelable && !e.bubbles;
    document.body.style.backgroundColor = '#b87432';
    setTimeout(function () {
        var focused = expected && document.activeElement === field && failures === 1 && submitted === 0;
        document.body.style.backgroundColor = focused ? '#623b81' : '#b83535';
    }, 100);
});
field.addEventListener('input', function () {
    if (field.value === 'ready' && failures === 1 && submitted === 0)
        document.body.style.backgroundColor = '#116796';
});

var probes = document.getElementById('patterns');
var emptyField = document.getElementById('empty');
var addresses = document.getElementById('addresses');
var events = [];
probes.addEventListener('submit', function (e) {
    e.preventDefault();
    events.push('submit');
});
function rejected(e) {
    e.preventDefault();
    events.push(e.target.id);
}
emptyField.addEventListener('invalid', rejected);
addresses.addEventListener('invalid', rejected);
function probe(control, value, mismatch, outcome) {
    control.value = value;
    var state = control.validity;
    events.length = 0;
    probes.requestSubmit();
    return state.patternMismatch === mismatch && !state.typeMismatch &&
           events.length === 1 && events[0] === outcome;
}
var results = [
    probe(emptyField, 'x', true, 'empty'),
    probe(emptyField, '', false, 'submit'),
    probe(addresses, 'alice@example.test, bob@example.test', false, 'submit'),
    probe(addresses, 'alice@example.test, bob@other.test', true, 'addresses')
];
document.body.style.backgroundColor = results.indexOf(false) < 0 ? '#356282' : '#932a32';
</script>"""
DONE = b'<!doctype html><body style="background:#24735c">Accepted</body>'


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
        if self.path not in ("/first", "/accepted?q=ready"):
            return self.send_error(400)
        body = PAGE if self.path == "/first" else DONE
        self.send_response(200)
        self.send_header("Content-Type", "text/html")
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Cache-Control", "no-store")
        self.end_headers()
        self.wfile.write(body)


def exercise(args, server):
    args.guestfwd = f"tcp:10.0.2.100:80-cmd:nc -N 127.0.0.1 {server.server_port}"
    qmp = str(args.output / "qmp")
    with boot(args, args.image, fresh=True, qmp=qmp, cpus=3) as guest, pointer(guest, qmp) as mouse:
        def sample(stage, expected):
            deadline = time.monotonic() + 15
            while True:
                time.sleep(.4)
                capture(guest, stage)
                with Image.open(args.output / f"{stage}.png") as image:
                    pixel = bytes(image.convert("RGB").getpixel((650, 310))).hex()
                if stage != "accepted" and (stage != "form" or server.visits):
                    check(server.visits == ["/first"], f"Premature submission: {server.visits}")
                if stage == "form":
                    check(pixel != "932a32", "Pattern validity or event mismatch")
                if pixel == expected:
                    print(stage, pixel, flush=True)
                    return
                check(time.monotonic() < deadline, f"{stage}: got {pixel}, expected {expected}")

        guest.enter("/Applications/Surf.app http://10.0.2.100/first")
        sample("form", "356282")
        mouse((160, 173), "left-down", "left-up")
        sample("invalid-focused", "623b81")
        # No click on the input. The invalid field must have keyboard focus.
        guest.text("ready")
        sample("edited", "116796")
        mouse((160, 173), "left-down", "left-up")
        sample("accepted", "24735c")
        time.sleep(1)
    check(server.visits == ["/first", "/accepted?q=ready"], f"Unexpected visits: {server.visits}")
    print("PASS empty pattern, multiple email, invalid focus, keyboard correction and one valid GET")


if __name__ == "__main__":
    run_fixture(Site, exercise)
