"""Compare two single-process windows_msaa patterns transcripts."""
import argparse
from pathlib import Path
import re


def records(text, *, candidate):
    # Serial output from other threads can precede a complete probe line.
    rows = iter(re.findall(r"MSAA [^\r\n]*", text))

    def take(expression):
        row = next(rows, None)
        match = re.fullmatch("MSAA " + expression, row or "")
        if not match:
            raise ValueError(f"expected {expression}, got {row!r}")
        return match.groups()

    api = "1[12]"
    levels = {}
    reserved = {}
    pairs = 0
    for fmt in ("RGBA8", "RGBA16F", "R11G11B10F", "D32F", "D24S8"):
        api, one, two, four = take(rf"D3D({api}) {fmt} x1=([1-9][0-9]*) x2=([0-9]+) x4=([0-9]+)")
        levels[fmt] = one, two, four
        for count, supported in ((2, two), (4, four)):
            if not int(supported):
                continue
            pairs += 1
            for index in ("fffffffd", "fffffffe", "ffffffff"):
                key = f"pattern {fmt} x{count} q={index}"
                hr, actual, quality = take(key + r" hr=([0-9a-f]{8}) got=([0-9]+)/([0-9a-f]{8})")
                if index != "fffffffd":
                    reserved[key] = hr, actual, quality
                elif candidate and (hr not in ("80070057", "887a0004") or
                                    (actual, quality) != ("0", "00000000")):
                    raise ValueError(f"{key} was not rejected cleanly")
    take(f"D3D{api} pattern_pairs={pairs}")
    if not pairs or next(rows, None) is not None:
        raise ValueError("empty coverage or extra MSAA records")
    return api, levels, reserved


def compare(before, after):
    api, levels, reserved = records(before, candidate=False)
    new_api, new_levels, new_reserved = records(after, candidate=True)
    if api != new_api or levels != new_levels:
        raise ValueError("API or advertised quality levels changed")
    for key, original in reserved.items():
        if original != new_reserved[key]:
            raise ValueError(f"{key} changed from {original} to {new_reserved[key]}")
    return len(reserved) // 2


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("before", type=Path)
    parser.add_argument("after", type=Path)
    args = parser.parse_args()
    try:
        pairs = compare(args.before.read_text(errors="replace"), args.after.read_text(errors="replace"))
    except ValueError as error:
        parser.error(str(error))
    print(f"Matched {pairs} format/sample pairs and {2*pairs} reserved selectors")
