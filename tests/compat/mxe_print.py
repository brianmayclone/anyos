#!/usr/bin/env python3
"""The print dialog of a macOS program: two copies in landscape reach a test
printer on this machine, then the pages become a PDF file. The guest has no
other network. Needs an image with MXE, `nc` and `pdfinfo`."""
import argparse
from http.server import HTTPServer
from pathlib import Path
import re
import subprocess
import sys
import threading

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent / "printing"))
from ipp_sink import Sink

STEPS = """
expect "create_window tid=\\\\d+ win=\\\\d+ size=460x392" 40
wait 2
double 597 362
text 2
click 597 496
wait 1
key down ret
wait 1
shot dialog
click 667 578
expect "printed 1 copies 2 paper 792 x 612" 20
wait 4
type "mxe run /Users/Shared/mxe/print window"
wait 6
click 376 578
wait 2
shot file
click 733 654
expect "printed 1 copies 1 paper" 20
type "mxe run /Users/Shared/mxe/print window"
wait 6
key esc
expect "printed 0 copies 1 paper" 20
"""

cli = argparse.ArgumentParser(description=__doc__)
cli.add_argument("--base", type=Path, required=True)
cli.add_argument("--output", type=Path, required=True)
cli.add_argument("--tests", type=Path, required=True, help="programs built from tests/mxe")
cli.add_argument("--command", type=Path, help="mxe command, if the image has an older one")
args = cli.parse_args()
args.output.mkdir(parents=True)
steps, printer = args.output / "steps.txt", args.output / "printer.conf"
steps.write_text(STEPS)
printer.write_text("ipp://10.0.2.100:631/pdf")
Sink.keep = []
with HTTPServer(("127.0.0.1", 0), Sink) as server:
    threading.Thread(target=server.serve_forever, daemon=True).start()
    subprocess.run([
        sys.executable, HERE / "mxe_app.py", "--base", args.base, "--output", args.output / "guest", "--cpus", "4",
        *(["--command", args.command] if args.command else []),
        "--file", f"{args.tests / 'print'}=/Users/Shared/mxe/print", "--file", f"{printer}=/System/etc/printer.conf",
        "--netdev", f"user,id=n0,restrict=on,guestfwd=tcp:10.0.2.100:631-cmd:nc -N 127.0.0.1 {server.server_port}",
        "--run", "mxe run /Users/Shared/mxe/print window", steps], check=True)
    server.shutdown()
assert len(Sink.keep) == 2 and Sink.keep[0] == Sink.keep[1], f"{len(Sink.keep)} documents instead of two equal ones"
pdf = args.output / "printed.pdf"
pdf.write_bytes(Sink.keep[0])
info = subprocess.check_output(["pdfinfo", pdf], text=True)
assert re.search(r"Title: +Bericht", info) and re.search(r"Pages: +2\b", info) and "792 x 612" in info, info
print("PASS two copies printed, a file saved, one job cancelled")
