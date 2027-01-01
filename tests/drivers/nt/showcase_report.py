#!/usr/bin/env python3
"""Judges the long run of a graphics card from its serial log: the desktop and programs of all
layers take turns on the card for 30 minutes. Ends with 0 only if nothing is missing.

  showcase_report.py VERIFY.LOG [--minutes 30] [--only vulkan,lxe] [--lost 64]

It is red if the processor draws anything, if the card reports an error, if a program is missing,
ends wrongly or does not tell its pictures per second and its longest picture, and if memory is lost."""
import argparse
import re
import sys
from pathlib import Path

# What has to take a turn: the name, and what tells it in the log of its turn
PROGRAMS = {
    "vulkan": r"PROOF Vulkan ", "opengl": r"PROOF OpenGL ", "d3d11": r"PROOF Direct3D-11 ",
    "d3d12": r"PROOF Direct3D-12 ", "godot": r"PROOF Godot-", "lxe": r"lxe linux execve: [^\n]*linux='/usr/bin/",
    "metal": r"^MXE_CARD ", "shotcut": r"Shotcut", "forger": r"^forger: |[\\/]forger\.exe'",
}
LAYERS = r"/System/bin/(?:wxe|lxe|mxe)|/Applications/Forger\.app"
START = re.compile(rf"^\[(\d+)\] spawn: '(?:{LAYERS})[^']*' -> T(\d+) ", re.M)
STAMP = re.compile(r"^\[(\d+)\] ", re.M)

# The processor in the place of the card, anywhere in the log
FELL_BACK = re.compile(
    r"^.*(?:GPU fallback|GPU draw failed|using software|the processor draws|the Windows driver does not work|"
    r"Failed to create Vulkan device|\[forger/fps\][^\n]* hw=0 ).*$", re.M)
SOFT = re.compile(r"llvmpipe|lavapipe|softpipe|swiftshader|Basic Render|\bWARP\b", re.I)
# Lines in which a program says what it draws with. A list of all devices is none of them.
DRAWS_WITH = re.compile(
    r'^(?:PROOF \S+ card "|GL_RENDERER *= *|Selected GPU \d+: |MXE Metal: [^"\n]*"|MXE_CARD name="|'
    r'graphics service: (?=[^\n]* is ready))([^\n]*)', re.M)
# The same reports as in the emergency stop of the runs: 0, 1, 3, 7, 10 and 18 come in good runs, too.
CARD_ERROR = re.compile(
    r"^.*(?:card reports (?:[245689]|1[1-79]|[2-9]\d+),|TDR occurred|Error occurred on GPUID|enters ResetFromTimeout|"
    r"exception in driver code|FATAL|PANIC|panicked at|SPIN TIMEOUT).*$", re.M)
LATE = re.compile(r"^.*(?:late GPU reply|keeps the old frame).*$", re.M)
# The compositor with desktop-proof tells about a picture of the desktop what has drawn it.
PHOTO = re.compile(r"^DESKTOP_PNG saved \S+ [1-9]\d*x[1-9]\d* card=(true|false) bdf=[0-9a-f]{4} "
                   r"pci=[0-9a-f]{4}:[0-9a-f]{4} surface=(true|false) glass=(true|false)$", re.M)
MEMORY = re.compile(r"^Mem: +\d+ KiB +\d+ KiB +(\d+) KiB", re.M)
SPEED = [r"speed: ([\d.]+) pictures per second", r"([\d.]+) pictures per second", r"= ([\d.]+) FPS", r" fps=(\d+) "]
LONGEST = re.compile(r"longest picture[^\d\n]*([\d.]+) ms|\[forger/fps\][^\n]* worst=(\d+)")
SLOW = 100  # ms, a picture that somebody has to explain


def tidy(data):
    """The log with whole lines: the kernel writes into the lines of programs"""
    text = data.decode(errors="replace").replace("\r", "")
    return re.sub(r"(?m)^((?!\[\d+\] )[^\n]+?)(\[\d+\] [^\n]*\n)", r"\2\1", text)


def turns(text):
    """Each program that somebody started: its name, when it began and ended, its exit code and what it said"""
    # Before the card works, services start, and some of them never end.
    found, after = [], max(0, text.find("NT display: started,"))
    for start in START.finditer(text):
        if start.start() < after:
            continue  # started by the program before
        end = re.compile(rf"^\[(\d+)\] lxe exit: tid={start[2]} [^\n]*?code=(-?\d+)", re.M).search(text, start.end())
        after = end.end() if end else len(text)
        said = text[start.start():after]
        # Shotcut also draws with Metal, and Forger may run in WXE. The most special name counts.
        names = [n for n, sign in PROGRAMS.items() if re.search(sign, said, re.M)]
        if not names:
            continue  # wxe setup and the like
        last = int(end[1]) if end else max(map(int, STAMP.findall(said)))
        found.append({"name": names[-1], "from": int(start[1]), "to": last,
                      "code": int(end[2]) if end else None, "said": said})
    return found


def judge(turn, card):
    """What is wrong with one turn, and its numbers"""
    said, wrong = turn["said"], []
    with_ = DRAWS_WITH.findall(said)
    if any(SOFT.search(w) for w in with_) or FELL_BACK.search(said):
        wrong.append("the processor drew")
    elif turn["name"] == "forger" and "[forger/fps]" in said:
        pass  # hw=1 in every line
    elif not with_:
        wrong.append("does not tell what it draws with")
    elif not card or not all(card in w for w in with_):
        wrong.append(f"draws with another card: {with_[0][:60]}")
    if "PROOF " in said and (not re.search(r"PROOF \S+ PASS", said) or re.search(r"PROOF \S+ FAIL", said)):
        wrong.append("did not pass")
    if re.search(r"^MXE_CARD [^\n]*failures=[1-9]", said, re.M):
        wrong.append("wrong pictures")
    if turn["code"] is None:
        wrong.append("did not end")
    # The end of a window is no error, whoever closes it with Ctrl+C. A crash is.
    elif turn["code"] not in (0, 130) or re.search(r"process \d+ exited with [1-9]", said):
        wrong.append("ended with an error")
    speeds = next((s for s in (re.findall(p, said) for p in SPEED) if s), [])
    longest = [float(a or b) for a, b in LONGEST.findall(said)]
    if not speeds:
        wrong.append("no pictures per second")
    if not longest:
        wrong.append("no longest picture")
    return wrong, [float(s) for s in speeds], max(longest, default=None)


def report(data, minutes=30, only=None, lost=64):
    """The lines of the report, and whether the run is good"""
    text, out, bad = tidy(data), [], []
    ready = re.search(r'^status: Some\(\["([^"]+)", "running"\]\)', text, re.M) or \
        re.search(r"^graphics service: (.+) is ready$", text, re.M)
    card = ready[1] if ready else None
    bad += [] if card else ["CARD: no driver of a card is running"]
    found = turns(text)

    out.append(f"{'program':<9}{'from s':>8}{'for s':>7}{'fps':>8}{'lowest':>8}{'longest ms':>12}  result")
    for turn in found:
        wrong, speeds, longest = judge(turn, card)
        bad += [f"PROGRAM {turn['name']} at {turn['from'] // 1000} s: {w}" for w in wrong]
        middle = f"{sorted(speeds)[len(speeds) // 2]:.1f}" if speeds else "-"
        low = f"{min(speeds):.1f}" if speeds else "-"
        out.append(f"{turn['name']:<9}{turn['from'] / 1000:>8.0f}{(turn['to'] - turn['from']) / 1000:>7.0f}{middle:>8}{low:>8}"
                   f"{'-' if longest is None else f'{longest:.0f}':>12}  {'FAIL: ' + ', '.join(wrong) if wrong else 'ok'}"
                   + (" (explain the longest picture)" if longest and longest > SLOW else ""))
    for name in only or PROGRAMS:
        if not any(t["name"] == name for t in found):
            bad.append(f"PROGRAM {name}: never ran")

    length = (found[-1]["to"] - found[0]["from"]) / 60000 if found else 0
    out.append(f"time: {length:.1f} of {minutes} minutes, {len(found)} turns")
    if length < minutes:
        bad.append(f"TIME: {length:.1f} minutes, not {minutes}")
    if found and "NT display: started," in text[text.find(found[0]["said"]):]:
        bad.append("CARD: its driver was started again between the programs")

    if "compositor: Vulkan 2D pixel test passed" not in text:
        bad.append("DESKTOP: the compositor never drew with the card")
    photos = PHOTO.findall(text)
    if ("true", "true", "true") not in photos:
        bad.append("DESKTOP: no picture of it that the card drew with glass")
    # A single picture may have no glass in it, but the card draws each one.
    if any("false" in photo[:2] for photo in photos):
        bad.append("DESKTOP: the card did not draw a picture of it")
    for what, pattern in ("PROCESSOR", FELL_BACK), ("CARD ERROR", CARD_ERROR):
        lines = [m[0].strip() for m in pattern.finditer(text)]
        bad += [f"{what}: {line[:150]}" for line in lines[:5]]
        bad += [f"{what}: {len(lines) - 5} more lines like these"] if len(lines) > 5 else []
    late = LATE.findall(text)
    out.append(f"late pictures of the desktop: {len(late)}" + (f", first: {late[0][:110]}" if late else ""))

    free = [int(m) // 1024 for m in MEMORY.findall(text)]
    out.append("free memory in MiB: " + (" ".join(map(str, free)) or "not measured"))
    if len(free) < 2:
        bad.append("MEMORY: needs `free` before the first and after the last program")
    elif free[0] - free[-1] > lost:
        bad.append(f"MEMORY: {free[0] - free[-1]} MiB less at the end, {lost} are allowed")
    return [f"card: {card}"] + out + [f"FAIL {b}" for b in bad] + ["RESULT " + ("FAIL" if bad else "PASS")], not bad


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    cli.add_argument("log", type=Path)
    cli.add_argument("--minutes", type=float, default=30)
    cli.add_argument("--only", type=lambda v: v.split(","), help="only these programs have to run: " + ",".join(PROGRAMS))
    cli.add_argument("--lost", type=int, default=64, metavar="MIB", help="memory that may be gone at the end")
    args = cli.parse_args()
    if unknown := set(args.only or ()) - set(PROGRAMS):
        cli.error("unknown: " + ", ".join(unknown))
    lines, good = report(args.log.read_bytes(), args.minutes, args.only, args.lost)
    print("\n".join(lines))
    sys.exit(not good)
