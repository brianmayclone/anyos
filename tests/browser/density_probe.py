"""Local CSS and srcset fixture for Surf desktop scaling measurements."""
from http.server import BaseHTTPRequestHandler
from io import BytesIO

from PIL import Image, ImageChops

REFERENCE = (17, 91, 183)
COLORS = {1: (209, 69, 23), 2: (24, 153, 85)}
PAGE = """<!doctype html><meta charset="utf-8"><title>Density</title>
<style>body{margin:16px;background:white}
#box{width:80px;height:40px;background:#115bb7}
img{display:block;margin-top:12px}</style>
<div id="box"></div>
<img id="sample" src="/@LOAD@/one.png" srcset="/@LOAD@/one.png 1x, /@LOAD@/two.png 2x">
<pre id="out"></pre>
<script>
const image = document.getElementById("sample");
let last = "";
let phase = 0;
function report(manual) {
    if (!image.complete || !image.naturalWidth) return;
    const rect = document.getElementById("box").getBoundingClientRect();
    const drawn = image.getBoundingClientRect();
    const url = image.currentSrc;
    const selected = url === location.origin + "/@LOAD@/one.png" ? 1 :
                     url === location.origin + "/@LOAD@/two.png" ? 2 : 0;
    const line = [window.devicePixelRatio, innerWidth, innerHeight,
        rect.width, rect.height, drawn.width, drawn.height,
        image.naturalWidth, image.naturalHeight, selected].join(" ");
    if (line === last) return;
    last = line;
    document.getElementById("out").textContent = line;
    if (manual === true) console.log("density @LOAD@ " + line);
}
image.addEventListener("load", report);
window.addEventListener("resize", report);
document.getElementById("box").onclick = function() {
    setTimeout(function() {
        last = "";
        phase++;
        console.log("measure @LOAD@ " + phase);
        report(true);
    }, 100);
};
report();
</script>"""


def candidate(density):
    data = BytesIO()
    Image.new("RGB", (48 * density, 32 * density), COLORS[density]).save(data, format="PNG")
    return data.getvalue()


class Fixture(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def do_GET(self):
        if self.path == "/first":
            self.server.trial += 1
            body = PAGE.replace("@LOAD@", str(self.server.trial)).encode()
            mime = "text/html"
        elif self.path == "/favicon.ico":
            self.send_response(204)
            self.end_headers()
            return
        else:
            parts = self.path.split("/")
            if len(parts) != 3 or not parts[1].isdigit() or parts[2] not in ("one.png", "two.png"):
                self.send_error(404)
                return
            body = candidate(1 if parts[2] == "one.png" else 2)
            mime = "image/png"
        self.server.visits.append(self.path)
        self.send_response(200)
        self.send_header("Content-Type", mime)
        self.send_header("Cache-Control", "no-store")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)


def rectangle(frame, color):
    """Return solid fill bounds, rejecting unrelated pixels with the same color."""
    diff = ImageChops.difference(frame, Image.new("RGB", frame.size, color))
    red, green, blue = diff.split()
    mask = ImageChops.lighter(red, ImageChops.lighter(green, blue)).point([255] + [0] * 255)
    bounds = mask.getbbox()
    if bounds is None:
        return None
    left, top, right, bottom = bounds
    if mask.histogram()[255] != (right - left) * (bottom - top):
        raise ValueError("Discontinuous sample color")
    return right - left, bottom - top


def measure(frame):
    rgb = frame.convert("RGB")
    reference = rectangle(rgb, REFERENCE)
    samples = [(density, size) for density, color in COLORS.items()
               if (size := rectangle(rgb, color)) is not None]
    if not reference or len(samples) != 1:
        raise ValueError("Expected a reference rectangle and one painted candidate")
    return reference, *samples[0]


def readings(log, trial, phase=1):
    """Read only the new log segment after one deliberate click."""
    markers = [line.partition(b"[surf-js] ")[2] for line in log.splitlines() if b"[surf-js] " in line]
    relevant = [line for line in markers if line.startswith((b"measure ", b"density "))]
    if len(relevant) != 2 or relevant[0] != f"measure {trial} {phase}".encode():
        raise ValueError("Missing or ambiguous click measurement")
    prefix = f"density {trial} ".encode()
    if not relevant[1].startswith(prefix):
        raise ValueError("Missing JS measurement")
    values = tuple(map(float, relevant[1][len(prefix):].split()))
    if len(values) != 10:
        raise ValueError("Incomplete JS measurement")
    return values


def compare(scale, values, pixels, visits, trial, *, previous=None):
    """Report each mismatch independently. The selected candidate is never inferred from JS."""
    ratio, vw, vh, bw, bh, iw, ih, nw, nh, selected = values
    reference, painted, size = pixels
    density = 1 if scale == 100 else 2
    name = "one.png" if density == 1 else "two.png"
    requests = [path for path in visits if path.startswith(f"/{trial}/")]
    target = f"/{trial}/{name}"
    if previous is None:
        requested = requests == [target]
    else:
        # A scale change can reuse an already loaded candidate of this page.
        prior = [path for path in previous if path.startswith(f"/{trial}/")]
        requested = (bool(prior) and visits[:len(previous)] == previous
                     and (visits[len(previous):] == [target] or (visits == previous and target in prior)))
    checks = {
        "devicePixelRatio": ratio == scale / 100,
        "viewport": vw > 0 and vh > 0,
        "reference CSS": (bw, bh) == (80, 40),
        "reference pixels": reference == (80 * scale // 100, 40 * scale // 100),
        "image CSS": (iw, ih) == (48, 32),
        "natural size": (nw, nh) == (48, 32),
        "image pixels": size == (48 * scale // 100, 32 * scale // 100),
        "currentSrc": selected == density,
        "painted source": painted == density,
        "requests": requested,
    }
    return [key for key, passed in checks.items() if not passed]
