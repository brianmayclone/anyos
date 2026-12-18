"""Cross-check live, registered MCP views against independent semantic queries."""
import argparse
from pathlib import Path
import re
import sys
import time

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from compat.desktop import options, desktop
from compat.run import check


EXPECTED = {
    b"calc_display": b"Label",
    b"notepad_documents": b"TextEditor",
    b"paint_tools": b"Canvas",
    b"clock_time": b"Canvas",
    b"calendar_date": b"Button",
    b"mousetest_devices": b"Canvas",
    b"minesweeper_board": b"Button",
}


def verify(result):
    matches = re.findall(rb"ai: PASS live view (\w+) (\w+) controls=[1-9]\d*", result)
    check(len(matches) == len(EXPECTED) and dict(matches) == EXPECTED,
          "unverified or duplicate active application view")
    check(b"ai: PASS desktop MCP Calculator 7 + 5 = 12" in result,
          "Calculator interaction was not verified")
    check(b"ai: PASS live application views" in result, "active application test incomplete")
    check(b'"jsonrpc":' not in result, "MCP traffic written to serial")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    options(parser, "build/test-live-views")
    args = parser.parse_args()
    with desktop(args, memory_mib=3072) as (guest, _):
        guest.enter("ai selftest --live-views")
        finished = guest.done.replace(b"code=0 ", rb"code=(\d+) ")
        output = bytearray()
        for tool in EXPECTED:
            marker = rb"ai: PASS live view " + tool + rb" "
            block = guest.wait(marker + rb"|\[permdialog\] entering event loop|" + finished, 25)
            if block.endswith(b"entering event loop"):
                # The image is offline and disposable. Exercise the normal
                # permission dialog, only for this known test application.
                expected = b"calculator" if tool == b"calc_display" else tool.split(b"_")[0]
                ids = re.findall(rb"\[permdialog\] app_id='([^']+)'", block)
                check(ids == [b"com.anyos." + expected], "unexpected permission prompt")
                time.sleep(.5)
                guest.key("ret")
                block += guest.wait(marker + b"|" + finished, 20)
            check(marker in block, f"missing {tool.decode()} in {guest.log}")
            output.extend(block)
            path = guest.log.with_name(f"{tool.decode()}.png")
            guest.send(f'screendump "{path}" -f png')
            check(path.is_file(), f"missing screenshot {path}")
        block = guest.wait(finished, 15)
        check(re.search(finished, block)[1] == b"0", "live view test failed")
        output.extend(block)
        verify(output)
    print("PASS live MCP views for seven applications")


if __name__ == "__main__":
    main()
