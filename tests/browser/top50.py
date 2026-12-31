#!/usr/bin/env python3
"""Compare static first frames in Surf and Chrome. Network access only with --capture."""
import argparse
import csv
import hashlib
import html
from html.parser import HTMLParser
from http.client import HTTPException
import ipaddress
import json
from pathlib import Path
import re
import socket
import statistics
import subprocess
import time
from urllib.error import HTTPError
from urllib.parse import urljoin, urlsplit
from urllib.request import build_opener, HTTPRedirectHandler, Request

HERE = Path(__file__).resolve().parent
WIDTH, HEIGHT = 1365, 900
LIMIT = 4 * 1024 * 1024


class NoRedirect(HTTPRedirectHandler):
    def redirect_request(self, *args):
        return None


def fetch(url, mime):
    """Bound downloads, reject local hosts, and check each HTTPS redirect."""
    for _ in range(6):
        parts = urlsplit(url)
        if parts.scheme != "https" or not parts.hostname or parts.username is not None or (
                parts.port not in (443, None)):
            raise ValueError("invalid URL")
        for entry in socket.getaddrinfo(parts.hostname, 443, type=socket.SOCK_STREAM):
            if not ipaddress.ip_address(entry[-1][0]).is_global:
                raise ValueError("nonpublic address")
        req = Request(url, headers={"User-Agent": "anyOS-Surf-Layout-Test/1.0", "Accept": mime})
        try:
            response = build_opener(NoRedirect).open(req, timeout=8)
        except HTTPError as error:
            if error.code not in (301, 302, 303, 307, 308) or not error.headers.get("Location"):
                raise
            url = urljoin(url, error.headers["Location"])
            continue
        with response:
            if response.headers.get_content_type() != mime:
                raise ValueError("unexpected MIME type")
            data = response.read(LIMIT + 1)
            if not data or len(data) > LIMIT:
                raise ValueError("empty or large response")
            return url, data.decode(response.headers.get_content_charset() or "utf-8", "replace")
    raise ValueError("redirect limit")


class Sheets(HTMLParser):
    """Find source offsets, preserving the original HTML between link elements."""
    def __init__(self, base, document):
        super().__init__()
        self.base = base
        self.links = []
        self.refresh = []
        self.starts = [0] + [n + 1 for n, c in enumerate(document) if c == "\n"]
        self.feed(document)
        self.close()

    def handle_starttag(self, tag, attrs):
        attrs = dict(attrs)
        line, column = self.getpos()
        start = self.starts[line - 1] + column
        end = start + len(self.get_starttag_text())
        if tag == "meta" and (attrs.get("http-equiv") or "").lower() == "refresh":
            self.refresh.append((start, end, ""))
        href = attrs.get("href")
        if not href:
            return
        if tag == "base":
            self.base = urljoin(self.base, href)
        rel = (attrs.get("rel") or "").lower().split()
        if tag == "link" and "stylesheet" in rel and "alternate" not in rel and "disabled" not in attrs:
            self.links.append((start, end, urljoin(self.base, href), attrs.get("media") or ""))


def save_snapshot(folder, document, replacements, refresh):
    # Do not let a redirect page send either renderer to another document.
    for start, end, css in sorted(replacements + refresh, reverse=True):
        document = document[:start] + css + document[end:]
    data = document.encode()
    (folder / "document.html").write_bytes(data)
    title = re.search(r"<title\b[^>]*>(.*?)</title>", document, re.I | re.S)
    challenge = r"captcha|blocked|robot check|denied|verify|challenge|just a moment"
    return dict(sha256=hashlib.sha256(data).hexdigest(), refresh_tags=len(refresh),
                possible_block=bool(title and re.search(challenge, title[1], re.I)))


def capture(url, folder):
    base, document = fetch(url, "text/html")
    sheets = Sheets(base, document)
    cache, replacements = {}, []
    deadline = time.monotonic() + 22
    total = len(document)
    for start, end, href, media in sheets.links:
        if len(cache) >= 16 or time.monotonic() >= deadline:
            break
        if href not in cache:
            try:
                cache[href] = fetch(href, "text/css")[1]
            except (OSError, ValueError, LookupError, HTTPException):
                cache[href] = ""
        css = cache[href]
        if not css or "</style" in css.lower() or total + len(css) > 3 * LIMIT:
            continue
        total += len(css)
        replacements.append((start, end, f'<style media="{html.escape(media)}">{css}</style>'))
    result = save_snapshot(folder, document, replacements, sheets.refresh)
    return dict(result, css=len(replacements), links=len(sheets.links))


def sites():
    with (HERE / "surf_top50.tsv").open() as source:
        rows = list(csv.DictReader((line for line in source if not line.startswith("#")), delimiter="\t"))
    if len({r["url"] for r in rows}) != 50 or len({r["rank"] for r in rows}) != 50 or len(rows) != 50:
        raise ValueError("expected 50 distinct sites and ranks")
    return rows


def collect(rows, root):
    root.mkdir(mode=0o700, parents=True, exist_ok=False)
    for row in rows:
        folder = root / row["rank"]
        folder.mkdir()
        try:
            row.update(capture(row["url"], folder))
        except HTTPError as error:
            row["error"] = f"HTTP {error.code}"
        except (OSError, ValueError, LookupError, HTTPException) as error:
            row["error"] = type(error).__name__
        (folder / "metadata.json").write_text(json.dumps(row))
        print(row["rank"], row["url"], row.get("error", "saved"), flush=True)


def reference(browser, document, folder):
    """Use a fresh offline JS-disabled context, even for sites with no CSS."""
    with browser.new_context(viewport={"width": WIDTH, "height": HEIGHT}, offline=True,
                             java_script_enabled=False, service_workers="block") as context:
        context.route("**/*", lambda route: route.abort())
        page = context.new_page()
        page.set_default_timeout(10000)
        page.set_content(document)
        if page.url != "about:blank":
            raise ValueError("unexpected navigation")
        # Only the test driver can evaluate code in this context.
        rects = page.evaluate("""() => {
            const boxes = [];
            for (const e of document.querySelectorAll('[id]')) {
                const b = e.getBoundingClientRect();
                if (b.height && b.width && b.bottom > 0 && b.right > 0 &&
                    b.y < innerHeight && b.x < innerWidth && e.id && e.id.length <= 256) {
                    boxes.push([e.id, [b.x, b.y, b.width, b.height].map(Math.round)]);
                }
            }
            return boxes;
        }""")
        page.screenshot(path=folder / "reference.png")
        return {"boxes": dict(rects), "chrome": browser.version}


def reference_snapshot(browser, folder):
    # Hash exactly what we pass to Chrome, including the original line endings.
    data = (folder / "document.html").read_bytes()
    result = reference(browser, data.decode("utf-8"), folder)
    result["sha256"] = hashlib.sha256(data).hexdigest()
    return result


def references(rows, root, chrome):
    from playwright.sync_api import sync_playwright, Error
    with sync_playwright() as driver, driver.chromium.launch(
        executable_path=chrome, chromium_sandbox=True, headless=True
    ) as browser:
        for row in rows:
            folder = root / row["rank"]
            source = folder / "document.html"
            if not source.exists():
                continue
            try:
                result = reference_snapshot(browser, folder)
            except (Error, ValueError) as error:
                result = {"error": type(error).__name__}
            (folder / "reference.json").write_text(json.dumps(result))
            print(row["rank"], result.get("error", "reference"), flush=True)


def run_once(binary, folder):
    from PIL import Image
    image = folder / "frame.raw"
    with (folder / "surf.log").open("wb") as errors:
        run = subprocess.run([binary, folder / "document.html", str(WIDTH), str(HEIGHT), image],
                             stdout=subprocess.PIPE, stderr=errors, timeout=15, check=True)
    pixels = Image.frombytes("RGB", (WIDTH, HEIGHT), image.read_bytes(), "raw", "BGRX")
    image.unlink()
    boxes = {}
    stats = None
    for line in run.stdout.decode().splitlines():
        if line.startswith("frame "):
            stats = list(map(int, line.split()[1:]))
        if line.startswith("box "):
            *coords, name = line.split()[1:]
            boxes[bytes.fromhex(name).decode()] = list(map(int, coords))
    if stats is None or len(stats) != 7:
        raise ValueError("missing frame timing")
    return stats, boxes, pixels


def compare(folder, binary, repeat):
    from PIL import Image, ImageChops, ImageStat
    row = json.loads((folder / "metadata.json").read_text())
    if "error" in row:
        return row
    if hashlib.sha256((folder / "document.html").read_bytes()).hexdigest() != row["sha256"]:
        raise ValueError("modified snapshot")
    samples = []
    signature = None
    for _ in range(repeat):
        stats, boxes, pixels = run_once(binary, folder)
        digest = hashlib.sha256(pixels.tobytes()).hexdigest()
        if signature and digest != signature:
            raise ValueError("unstable pixels")
        samples.append(stats)
        signature = digest
    pixels.save(folder / "surf.png")
    labels = ["nodes", "height", "parse_us", "style_us", "layout_us", "paint_us", "total_us"]
    row.update(zip(labels, map(statistics.median, zip(*samples))))
    row.update(frame_sha256=signature, samples=repeat, uniform=pixels.getcolors(maxcolors=1) is not None)
    if not (folder / "reference.json").exists():
        row["reference_error"] = "missing"
        return row
    reference_frame = json.loads((folder / "reference.json").read_text())
    if reference_frame.get("sha256") != row["sha256"]:
        row["reference_error"] = reference_frame.get("error", "modified snapshot")
        return row
    row["chrome"] = reference_frame["chrome"]
    expected = reference_frame["boxes"]
    matched = [max(abs(a - b) for a, b in zip(boxes[name], coords))
               for name, coords in expected.items() if name in boxes]
    row.update(visible_ids=len(expected), found=len(matched), within_4px=sum(n <= 4 for n in matched))
    with Image.open(folder / "reference.png") as original:
        ref = original.convert("RGB")
    if ref.size != pixels.size:
        raise ValueError("viewport mismatch")
    row["reference_uniform"] = ref.getcolors(maxcolors=1) is not None
    delta = ImageChops.difference(pixels, ref)
    row["rgb_mae"] = round(statistics.mean(ImageStat.Stat(delta).mean), 3)
    return row


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder", type=Path)
    phase = parser.add_mutually_exclusive_group()
    phase.add_argument("--capture", action="store_true", help="Download a new private fixture set")
    phase.add_argument("--reference", metavar="CHROME", help="Path to Chrome for offline reference frames")
    parser.add_argument("--binary", type=Path, default=HERE / "target/release/surf-frame")
    parser.add_argument("--repeat", type=int, default=3)
    parser.add_argument("--rank", type=int, action="append", help="Select specific ranks")
    args = parser.parse_args()
    rows = [r for r in sites() if not args.rank or int(r["rank"]) in args.rank]
    if not rows or args.repeat < 1:
        parser.error("select at least one valid rank and a positive repeat count")
    if args.capture:
        collect(rows, args.folder)
    elif args.reference:
        references(rows, args.folder, args.reference)
    else:
        if not args.binary.is_file():
            parser.error("build surf-frame first or supply --binary")
        for row in rows:
            try:
                result = compare(args.folder / row["rank"], args.binary, args.repeat)
            except (subprocess.SubprocessError, OSError, ValueError) as error:
                result = dict(row, error=f"replay {type(error).__name__}")
            print(json.dumps(result), flush=True)


if __name__ == "__main__":
    main()
