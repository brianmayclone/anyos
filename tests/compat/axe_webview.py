"""Exercise the running tests/axe/webview app after AXE_WINDOW_READY.

Use the stock 1024×768 desktop with a centered 420×629 AXE window.
The caller installs and closes the app.
"""
import re
import time

from PIL import Image

from axe_web_service import verify_service_exit, wait_service_exit
from qmp_mouse import pointer
from run import check

YELLOW = (255, 255, 0)
RED, GREEN = (255, 0, 0), (0, 255, 0)
RESULT = b'WEBVIEW_OK ["Pressed","https://example.test/app/",42]'


def button(image, color, top=65, *, exact_width=False):
    # At scale 1000 the button covers 200×60 pixels, apart from the
    # label and cursor. Ignore isolated patches of color in the window.
    left = 302 - 3
    # Include the leading edges even when a button shifts up or left.
    top -= 3
    area = image.crop((left, top, left + 240, top + 160))
    rows = [0] * area.height
    columns = [0] * area.width
    for y in range(area.height):
        for x in range(area.width):
            if area.getpixel((x, y)) == color:
                rows[y] += 1
                columns[x] += 1
    xs = [x for x, n in enumerate(columns) if n >= 36]
    ys = [y for y, n in enumerate(rows) if n >= 120]
    if len(xs) < 180 or len(ys) < 54:
        return None
    width, height = xs[-1] - xs[0] + 1, ys[-1] - ys[0] + 1
    if exact_width and width != 200:
        return None
    if 198 <= width <= 202 and 58 <= height <= 62:
        return left + (xs[0] + xs[-1]) // 2, top + (ys[0] + ys[-1]) // 2
    return None


def initial_size(image, height=300):
    # The gradient ends against the black Android parent on both axes.
    x, y = 302 + 400 - 1, 65 + height - 1
    black = (0, 0, 0)
    return (image.getpixel((x, y)) != black and image.getpixel((x + 1, y)) == black
            and image.getpixel((x, y + 1)) == black)


def resized(image):
    # The last 17 rows and columns did not belong to the initial 400×300 page.
    x, y = 302 + 417 - 1, 65 + 317 - 1
    return (image.crop((x - 16, y - 16, x + 1, y + 1)).getcolors(1) == [(289, (0, 0, 255))]
            and image.getpixel((x + 1, y)) == (0, 0, 0)
            and image.getpixel((x, y + 1)) == (0, 0, 0))


def wait_button(guest, name, color, *, after_resize=False, top=65, height=300, exact_width=False):
    deadline = time.monotonic() + 30
    while time.monotonic() < deadline:
        guest.screenshot(name)
        with Image.open(guest.log.with_name(f"{guest.log.stem}-{name}.png")) as image:
            check(image.size == (1024, 768), "requires the standard test desktop")
            rgb = image.convert("RGB")
            center = button(rgb, color, top, exact_width=exact_width)
            if not (resized(rgb) if after_resize else initial_size(rgb, height)):
                center = None
        if center is not None:
            return center
        time.sleep(.2)
    raise TimeoutError(f"unexpected picture in {name}")


def check_unsupported(guest):
    # The answer can precede AXE_WINDOW_READY. Use the log of this fresh guest.
    reports = guest.log.read_bytes().splitlines()
    check(sum(b"AXE_WEB_UNSUPPORTED LoadStatic" in line for line in reports) == 1,
          "expected one rejection of LoadStatic")
    guest.screenshot("web-unsupported")
    with Image.open(guest.log.with_name(f"{guest.log.stem}-web-unsupported.png")) as image:
        rgb = image.convert("RGB")
        check(resized(rgb) and button(rgb, GREEN) == (401, 94), "upper page lost on rejection")
        # Either the black parent or an initial empty white frame can be visible.
        colors = rgb.crop((302, 405, 702, 525)).getcolors(1)
        check(colors in ([(48000, (0, 0, 0))], [(48000, (255, 255, 255))]),
              "rejected static page was not blank")
    print("PASS AXE LoadStatic rejected, lower view blank, upper view still active")


def exercise(guest, qmp, *, expect_unsupported=False):
    center = wait_button(guest, "web-red", RED)
    with pointer(guest, qmp) as mouse:
        mouse(center, "left-down", "left-up", (804, 410))
    log = guest.wait(re.escape(RESULT) + rb"|WEBVIEW_FAILED|AXE_WINDOW_CLOSED", 30)
    check(RESULT in log, "WebView did not return the pressed label, base URL and script result")
    check(wait_button(guest, "web-green", GREEN) == center, "WebView button moved after the click")
    print("PASS AXE WebView red to green, base URL and script result", center)
    with pointer(guest, qmp) as mouse:
        mouse((500, 580), "left-down", "left-up", (804, 410))
    answer = RESULT.replace(b"WEBVIEW_OK", b"WEBVIEW_RESIZED")
    log = guest.wait(re.escape(answer) + rb"|WEBVIEW_FAILED|AXE_WINDOW_CLOSED", 30)
    check(b"WEBVIEW_URLS_PRESERVED" in log, "text/plain replaced a WebView URL")
    check(answer in log, "WebView lost the document after resize")
    check(wait_button(guest, "web-resized", GREEN, after_resize=True) == center,
          "WebView button moved during resize")
    print("PASS AXE WebView 417x317 with blue corner and original document")

    if expect_unsupported:
        check_unsupported(guest)
        reload_lower(guest, qmp)
        return

    # The second WebView keeps Android's default JavaScript setting.
    lower = wait_button(guest, "web-static", YELLOW, after_resize=True, top=405)
    with pointer(guest, qmp) as mouse:
        mouse(lower, "left-down", "left-up", (804, 410))
    answer = b"WEBVIEW_STATIC_OK null"
    log = guest.wait(answer + rb"|WEBVIEW_FAILED|AXE_WINDOW_CLOSED", 30)
    check(answer in log, "Static WebView unexpectedly returned a script result")
    time.sleep(1)
    check(wait_button(guest, "web-static-clicked", YELLOW, after_resize=True, top=405) == lower,
          "Static WebView button moved during the click")
    print("PASS AXE static WebView remained yellow and returned null", lower)


def exercise_single(guest, qmp):
    """Use Single with a service that predates LoadStatic."""
    marker = b"AXE_WEB_UNSUPPORTED LoadStatic"
    if marker not in guest.log.read_bytes():
        guest.wait(marker, 30)
    # Give a service that lost its last client time to exit.
    time.sleep(2)
    guest.screenshot("single-blank")
    with Image.open(guest.log.with_name(f"{guest.log.stem}-single-blank.png")) as image:
        colors = image.convert("RGB").crop((302, 65, 702, 365)).getcolors(1)
        check(colors in ([(120000, (0, 0, 0))], [(120000, (255, 255, 255))]),
              "single rejected page was not blank")
    with pointer(guest, qmp) as mouse:
        mouse((500, 580), "left-down", "left-up", (804, 410))
    center = wait_button(guest, "single-red", RED)
    with pointer(guest, qmp) as mouse:
        mouse(center, "left-down", "left-up", (804, 410))
    log = guest.wait(re.escape(RESULT) + rb"|WEBVIEW_FAILED|AXE_WINDOW_CLOSED", 30)
    check(RESULT in log, "single explicit load failed")
    check(wait_button(guest, "single-green", GREEN) == center, "single button moved")
    check(guest.log.read_bytes().count(marker) == 1, "expected one rejection")
    print("PASS AXE single WebView explicit load after rejection", center)


def reload_lower(guest, qmp):
    with pointer(guest, qmp) as mouse:
        mouse((500, 580), "left-down", "left-up", (804, 410))
    lower = wait_button(guest, "web-new-page", RED, after_resize=True, top=405)
    with pointer(guest, qmp) as mouse:
        mouse(lower, "left-down", "left-up", (804, 410))
    answer = b'WEBVIEW_RELOADED ["Pressed","https://example.test/app/next/",42]'
    log = guest.wait(re.escape(answer) + rb"|WEBVIEW_FAILED|AXE_WINDOW_CLOSED", 30)
    check(answer in log, "new explicit load failed")
    check(wait_button(guest, "web-reloaded", GREEN, after_resize=True, top=405) == lower,
          "reloaded button moved")
    print("PASS AXE explicit load in lower view", lower)


def exercise_disconnect(guest, qmp):
    """Test service closes the static connection on its first pointer event."""
    exercise(guest, qmp)
    marker = b"Web page disconnected"
    before = guest.log.read_bytes()
    check(marker in before and b"WEBVIEW_RELOADED" not in before,
          "expected a disconnect before the explicit load")
    reload_lower(guest, qmp)
    log = guest.log.read_bytes()
    check(log.count(b"spawn: '/System/bin/webview'") == 1, "expected one service launch")
    check(log.count(b"AXE_WINDOW_READY") == 1, "expected one app window")
    check(b"AXE_WEB_UNSUPPORTED" not in log, "unexpected Unsupported response")
    print("PASS AXE explicit load after connection loss")


def exercise_wheel(guest, qmp):
    """Scroll the resized document and return to the pressed button."""
    exercise(guest, qmp)
    with pointer(guest, qmp) as mouse:
        mouse((600, 250), "wheel-down", "wheel-down", "wheel-down", (804, 410))
    time.sleep(2)
    guest.screenshot("web-down")
    with Image.open(guest.log.with_name(f"{guest.log.stem}-web-down.png")) as image:
        rgb = image.convert("RGB")
        upper = rgb.crop((302, 65, 719, 382))
        check(resized(rgb) and all(color != GREEN for _, color in upper.getcolors(417 * 317)), "upper button did not scroll away")
        check(button(rgb, YELLOW, 405) == (401, 434), "lower view changed during scroll")
    with pointer(guest, qmp) as mouse:
        mouse((600, 250), "wheel-up", "wheel-up", "wheel-up", (804, 410))
    check(wait_button(guest, "web-up", GREEN, after_resize=True) == (401, 94),
          "pressed button did not return after scrolling")
    with Image.open(guest.log.with_name(f"{guest.log.stem}-web-up.png")) as image:
        check(button(image.convert("RGB"), YELLOW, 405) == (401, 434),
              "lower view changed on return")
    # The first real click must not be consumed by a pending wheel event.
    reload_lower(guest, qmp)
    print("PASS AXE wheel down, up and next click")


def exercise_navigation(guest, qmp):
    """Navigation activity reports a link click without replacing the page."""
    center = wait_button(guest, "nav-before", RED)
    with pointer(guest, qmp) as mouse:
        mouse(center, "left-down", "left-up", (804, 410))
    answer = b'WEBVIEW_NAVIGATION_OK https://example.test/app/next ["Next","https://example.test/app/"]'
    log = guest.wait(re.escape(answer) + rb"|WEBVIEW_FAILED|AXE_WINDOW_CLOSED", 30)
    check(answer in log, "wrong navigation target or document")
    preserved = b"WEBVIEW_OVERSIZE_PRESERVED"
    log = guest.wait(preserved + rb"|WEBVIEW_FAILED|AXE_WINDOW_CLOSED", 30)
    check(preserved in log, "oversized load changed the document")
    time.sleep(1)
    check(wait_button(guest, "nav-after", RED) == center, "link moved after navigation proposal")
    log = guest.log.read_bytes()
    check(log.count(answer) == 1 and b"WEBVIEW_FAILED" not in log, "unexpected link callbacks")
    check(log.count(preserved) == 1 and log.index(answer) < log.index(preserved),
          "unexpected oversized load result")
    print("PASS AXE navigation proposal and original document", center)


ENCODED = [b'WEBVIEW_ENCODED_OK ' + step + b' ["Pressed",233,8364]'
           for step in (b"clicked", b"base64", b"utf8", b"mime")]
TITLES = [b"WEBVIEW_PROGRESS_OK 100", b"WEBVIEW_TITLE_OK 1 Page of a program",
          b"WEBVIEW_FINISHED_OK initial",
          b"WEBVIEW_HEIGHT_OK before 1200 300", b"WEBVIEW_HEIGHT_OK after 1200 300",
          b"WEBVIEW_TITLE_OK 2 Changed", b"WEBVIEW_HEIGHT_OK grown 1560 300"]


def verify_offline(log, expected):
    """Check all callbacks through teardown in a single-launch log."""
    tid = verify_service_exit(log)
    check(re.search(rb"AXE_WINDOW_CLOSED 0\s", log), "incomplete window status")
    start = log.index(b"spawn: '/System/bin/webview'")
    end = log.index(b"AXE_WINDOW_CLOSED")
    reports = list(re.finditer(rb"WEBVIEW_(?:TITLE|HEIGHT|PROGRESS|FINISHED|ENCODED|PAGING|RESIZE|SCROLL|CLEAR|POSITION|NESTED)_OK [^\r\n]*", log))
    check([m[0] for m in reports] == expected and b"WEBVIEW_FAILED" not in log
          and all(start < m.start() < end for m in reports), "wrong offline callback sequence")
    return tid


def finish_offline(guest, expected):
    """Call after closing the test window in a fresh guest."""
    wait_service_exit(guest)
    return verify_offline(guest.log.read_bytes(), expected)


def exercise_encoded(guest, qmp):
    """Check that the original UTF-8 page survives rejected loadData calls."""
    center = wait_button(guest, "encoded-before", RED)
    with pointer(guest, qmp) as mouse:
        mouse(center, "left-down", "left-up", (804, 410))
    expected = ENCODED
    log = guest.wait(re.escape(expected[-1]) + rb"|WEBVIEW_FAILED|AXE_WINDOW_CLOSED", 30)
    check(expected[-1] in log and b"WEBVIEW_FAILED" not in log, "wrong decoded document")
    check(wait_button(guest, "encoded-after", GREEN) == center, "encoded button moved")
    log = guest.log.read_bytes()
    reports = re.findall(rb"WEBVIEW_ENCODED_OK [^\r\n]*", log)
    check(reports == expected and b"WEBVIEW_FAILED" not in log, "wrong decoded document sequence")
    print("PASS AXE Base64 HTML and rejected inputs", center)


def exercise_titles(guest, qmp):
    """Match both UI title callbacks to the page and its click."""
    first, grown = TITLES[2], TITLES[-1]
    failure = rb"|WEBVIEW_FAILED|AXE_WINDOW_CLOSED"
    log = guest.log.read_bytes()
    if first not in log:
        log = guest.wait(first + failure, 30)
    check(first in log and b"WEBVIEW_FAILED" not in log, "missing initial page completion")
    center = wait_button(guest, "title-before", RED)
    log = guest.log.read_bytes()
    check(not any(item in log for item in TITLES[3:]) and b"WEBVIEW_FAILED" not in log,
          "title changed before click")
    with pointer(guest, qmp) as mouse:
        mouse(center, "left-down", "left-up", (804, 410))
    guest.wait(grown + failure, 30)
    check(wait_button(guest, "title-after", GREEN) == center, "title button moved")
    log = guest.log.read_bytes()
    check(re.findall(rb"WEBVIEW_(?:TITLE|HEIGHT|PROGRESS|FINISHED)_OK [^\r\n]*", log) == TITLES
          and b"WEBVIEW_FAILED" not in log, "wrong title sequence")
    print("PASS AXE titles and document growth at fixed viewport height", center)


BLUE = (0, 0, 255)
PAGE_COLORS = (GREEN, YELLOW, BLUE, RED) * 2 + (GREEN, BLUE, YELLOW, BLUE, GREEN, RED)
PAGING = [f"WEBVIEW_PAGING_OK {step}".encode() for step in range(1, len(PAGE_COLORS) + 1)]


def exercise_paging(guest, qmp, *, short=False):
    """Check page steps, both edge jumps and the return values at both ends."""
    center = wait_button(guest, "paging-0", RED)
    with pointer(guest, qmp) as mouse:
        for step, color in enumerate(PAGE_COLORS, 1):
            mouse(center, "left-down", "left-up", (804, 410))
            expected = PAGING[step - 1]
            log = guest.wait(expected + rb"|WEBVIEW_FAILED|AXE_WINDOW_CLOSED", 30)
            check(expected in log, f"page move {step} failed")
            # After reaching the bottom the short last section leaves a strip
            # of the preceding section visible, also on the return trip.
            offset = 83 if short and step in (2, 3, 5, 6, 11, 12, 13) else 0
            actual = wait_button(guest, f"paging-{step}", color, top=65 + offset)
            check(actual == (center[0], center[1] + offset), f"wrong page offset at step {step}")
    print("PASS AXE page steps, edge jumps and immediate reversals", center)


RESIZE = [b"WEBVIEW_RESIZE_OK 1 317 883", b"WEBVIEW_SCROLL_OK 0 883",
          b"WEBVIEW_RESIZE_OK 2 400 800", b"WEBVIEW_SCROLL_OK 883 800",
          b"WEBVIEW_RESIZE_OK 3 400 400", b"WEBVIEW_SCROLL_OK 800 400",
          b"WEBVIEW_RESIZE_OK 4 400 0", b"WEBVIEW_SCROLL_OK 400 0"]


def exercise_page_resize(guest, qmp):
    """Check the last section before and after extending the viewport."""
    center = wait_button(guest, "extent-0", RED, height=317)
    pictures = [(YELLOW, 317, 17), (YELLOW, 400, 100), (BLUE, 400, 200), (RED, 400, 0)]
    with pointer(guest, qmp) as mouse:
        for step, (color, height, dy) in enumerate(pictures, 1):
            mouse(center, "left-down", "left-up", (804, 410))
            expected = RESIZE[2 * step - 1]
            log = guest.wait(expected + rb"|WEBVIEW_FAILED|AXE_WINDOW_CLOSED", 30)
            check(expected in log, f"wrong scroll metrics at step {step}")
            actual = wait_button(guest, f"extent-{step}", color, height=height, top=65 + dy)
            check(actual == (401, 94 + dy), f"wrong button after resize step {step}")
    print("PASS AXE viewport growth at bottom and two steps back")


CLEAR = [b"WEBVIEW_CLEAR_OK down", b"WEBVIEW_CLEAR_OK 900 0", b"WEBVIEW_CLEAR_OK callbacks 24"]


def cleared_page(image):
    if image.size != (1024, 768):
        return False
    colors = image.crop((302, 65, 702, 365)).getcolors(1)
    return colors in ([(120000, (0, 0, 0))], [(120000, (255, 255, 255))])


def exercise_page_clear(guest, qmp):
    center = wait_button(guest, "clear-top", RED)
    with pointer(guest, qmp) as mouse:
        for index, expected in enumerate(CLEAR[:2]):
            mouse(center, "left-down", "left-up", (804, 410))
            log = guest.wait(expected + rb"|WEBVIEW_FAILED|AXE_WINDOW_CLOSED", 30)
            check(expected in log, "unexpected clearView state")
            if index == 0:
                check(wait_button(guest, "clear-bottom", YELLOW) == center, "missing bottom")
    log = guest.wait(CLEAR[2] + rb"|WEBVIEW_FAILED|AXE_WINDOW_CLOSED", 30)
    check(CLEAR[2] in log, "missing or reordered callbacks after clearView")
    deadline = time.monotonic() + 10
    while time.monotonic() < deadline:
        guest.screenshot("clear-empty")
        with Image.open(guest.log.with_name(f"{guest.log.stem}-clear-empty.png")) as image:
            if cleared_page(image.convert("RGB")):
                print("PASS AXE clearView reset from 900 to 0 and blank viewport")
                return
        time.sleep(.2)
    raise TimeoutError("page still visible after clearView")


POSITION = [b"WEBVIEW_POSITION_OK %d %d" % (i, y)
            for i, y in enumerate((217, 517, 900, 600, 0), 1)]


def exercise_position(guest, qmp):
    center = wait_button(guest, "position-0", RED)
    with pointer(guest, qmp) as mouse:
        for step, color in enumerate((GREEN, BLUE, YELLOW, BLUE, RED), 1):
            mouse(center, "left-down", "left-up", (804, 410))
            expected = POSITION[step - 1]
            log = guest.wait(expected + rb"|WEBVIEW_FAILED|AXE_WINDOW_CLOSED", 30)
            check(expected in log, f"scrollTo/By offset mismatch at step {step}")
            dy = 83 if step <= 2 else 0
            actual = wait_button(guest, f"position-{step}", color, top=65 + dy, exact_width=True)
            check(actual == (401, 94 + dy), f"scrollTo/By picture mismatch at step {step}")
    print("PASS AXE absolute and relative view scrolling")


NESTED = [b"WEBVIEW_NESTED_OK 217 517 217", b"WEBVIEW_NESTED_OK top"]


def exercise_nested(guest, qmp):
    center = wait_button(guest, "nested-start", RED)
    with pointer(guest, qmp) as mouse:
        for i, (color, dy) in enumerate(((GREEN, 83), (RED, 0))):
            mouse(center, "left-down", "left-up", (804, 410))
            log = guest.wait(NESTED[i] + rb"|WEBVIEW_FAILED|AXE_WINDOW_CLOSED", 30)
            check(NESTED[i] in log, "listener scroll return failed")
            actual = wait_button(guest, f"nested-{i}", color, top=65 + dy)
            check(actual == (401, 94 + dy), "unexpected section after nested scrolling")
    print("PASS AXE listener returned to the reported offset and paged up")
