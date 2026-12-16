#!/usr/bin/env python3
"""Check a guest serial trace of one default Speedometer 3.1 run.

Only the original result page supplies the score and uncertainty. This tool
checks coverage and reports elapsed times from measurements made in anyOS.
"""
import argparse
import csv
from pathlib import Path
import re
from statistics import median

SUITES = """TodoMVC-JavaScript-ES5 TodoMVC-JavaScript-ES6-Webpack-Complex-DOM
TodoMVC-WebComponents TodoMVC-React-Complex-DOM TodoMVC-React-Redux
TodoMVC-Backbone TodoMVC-Angular-Complex-DOM TodoMVC-Vue TodoMVC-jQuery
TodoMVC-Preact-Complex-DOM TodoMVC-Svelte-Complex-DOM TodoMVC-Lit-Complex-DOM
NewsSite-Next NewsSite-Nuxt Editor-CodeMirror Editor-TipTap
Charts-observable-plot Charts-chartjs React-Stockcharts-SVG Perf-Dashboard""".split()
EVENT = re.compile(r"\[js-frame\] src=(resources/\S+)|"
                   r"\[js-measure\] (suite-[\w-]+|iteration-\d+) elapsed=(\d+)ms")


def measurements(trace):
    # COM1 is shared. Only join an interrupted elapsed value when we can
    # account for the foreign text, retaining the exact digits from the log.
    idle = r"\[surf-net +\d+ms\] visible worker idle, exiting \(remaining=\d+\)"
    exit_line = r"\[\d+\] lxe exit: tid=\d+ parent=\d+ code=0 waiter=\d+ children_killed=0"
    # The worker can interrupt before, during or after the digits.
    # Require both intact worker messages and at least one original digit.
    trace = re.sub(r"(\[js-measure\] [^\r\n]+? elapsed=\d*)" + idle + r"\r?\n"
                   + exit_line + r"\r?\n(\d*ms\b)", r"\1\2", trace)
    stats = (r"GPU-STATS: wake=\d+ dmg=\d+ anim=\d+ no_dmg=\d+ "
             r"lock_fail=\d+ idle=\d+\r?\n")
    trace = re.sub(r"(\[js-measure\] [^\r\n]+?-a?sync)" + stats + r"( elapsed=\d+ms\b)",
                   r"\1\2", trace)
    trace = re.sub(r"(\[js-measure\] [^\r\n]+? elapsed=\d*)" + stats + r"(\d*ms\b)",
                   r"\1\2", trace)
    # COM1 can interleave the two complete measurement lines inside a
    # compositor counter. Require both halves of that counter and the
    # matching async action. Never infer a missing digit or elapsed value.
    trace = re.sub(r"(\[js-measure\] [^\r\n]+?)-sync"
                   r"(GPU-STATS: wake=\d+ dmg=\d+ anim=\d+ no_dmg=\d+ lock_fail=)"
                   r"( elapsed=\d+ms\r?\n\1-async elapsed=\d+ms\r?\n)(\d+ idle=\d+\r?\n)",
                   r"\1-sync\3\2\4", trace)
    trace = re.sub(idle, "", trace)
    return re.sub(r"(GPU-STATS: wake=\d+ dmg=\d+ anim=\d+ no_dmg=\d+ lock_fail=\d+)\r?\n"
                  r"(\[js-measure\] [^\r\n]+? elapsed=)( idle=\d+)\r?\n(\d+ms\b)",
                  r"\1\3\n\2\4", trace)


def verify(trace):
    trace = measurements(trace)
    crash = re.search(r"EXCEPTION:|--- Thread Crash Report ---|PANIC|HEAP_LOCK TIMEOUT", trace)
    if crash:
        raise ValueError(f"guest diagnostic: {crash[0]}")
    events = iter(EVENT.findall(trace))
    elapsed = {name: [] for name in SUITES}
    sources = {}
    rounds = []

    def take(name):
        frame, label, value = next(events, ("", "end of trace", ""))
        if label != name:
            raise ValueError(f"round {len(rounds)}: expected {name or 'frame'}, got {label or frame}")
        return frame or int(value)

    for i in range(10):
        for suite in SUITES:
            frame = take("")
            if sources.setdefault(suite, frame) != frame:
                raise ValueError(f"round {i}: frame changed for {suite}")
            take(f"suite-{suite}-prepare")
            elapsed[suite].append(take(f"suite-{suite}"))
        rounds.append(take(f"iteration-{i}"))
    if next(events, None) is not None:
        raise ValueError("unexpected additional measurements after round 9")
    return rounds, elapsed


def actions(trace):
    """Match the 58 sync/async pairs in every complete iteration."""
    rounds = re.split(r"\[js-measure\] iteration-\d+ elapsed=\d+ms", measurements(trace))
    if len(rounds) != 11:
        raise ValueError("expected ten complete rounds")
    result = {}
    for i, current in enumerate(rounds[:-1]):
        entries = re.findall(r"\[js-measure\] ([^\r\n]+?)-(sync|async) elapsed=(\d+)ms", current)
        if len(entries) != 116:
            raise ValueError(f"round {i}: expected 116 action measurements, got {len(entries)}")
        names = []
        for (name, first, sync), (other, second, async_ms) in zip(entries[::2], entries[1::2]):
            if name != other or first != "sync" or second != "async" or name in names:
                raise ValueError(f"round {i}: unmatched or duplicate action {name}")
            names.append(name)
            result.setdefault(name, []).append((int(sync), int(async_ms)))
        suites = list(dict.fromkeys(n.partition(".")[0] for n in names))
        if list(result) != names or suites != SUITES:
            raise ValueError(f"round {i}: inconsistent action sequence")
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("serial", type=Path)
    parser.add_argument("--csv", type=Path, help="write the measured suite times in ms")
    parser.add_argument("--actions-csv", type=Path, help="verify and export individual sync and async timings")
    args = parser.parse_args()
    try:
        trace = args.serial.read_text(errors="replace")
        rounds, elapsed = verify(trace)
        if args.actions_csv:
            timings = actions(trace)
            with args.actions_csv.open("w", newline="", encoding="utf-8") as output:
                writer = csv.writer(output)
                writer.writerow(["action", "round", "sync_ms", "async_ms"])
                for name, times in timings.items():
                    for i, (sync, async_ms) in enumerate(times):
                        writer.writerow([name, i+1, sync, async_ms])
            print(f"PASS {len(timings)} action pairs per round")
    except (OSError, ValueError) as err:
        parser.error(str(err))
    if args.csv:
        with args.csv.open("w", newline="", encoding="utf-8") as output:
            writer = csv.writer(output)
            writer.writerow(["suite", "median_ms"] + [f"round_{i+1}_ms" for i in range(len(rounds))])
            for name in SUITES:
                writer.writerow([name, median(elapsed[name]), *elapsed[name]])
            # The benchmark measures each full round separately. It includes
            # preparation time, so this is not the sum of the above rows.
            writer.writerow(["full_iteration", median(rounds), *rounds])
    print(f"PASS {len(rounds)} rounds, {sum(map(len, elapsed.values()))} frames, "
          f"{sum(rounds) / 1000:.3f} s total measured iteration time")
    print("Median suite times excluding prepare")
    for name in sorted(elapsed, key=lambda n: median(elapsed[n]), reverse=True):
        print(f"{median(elapsed[name]):7.1f} ms  {name}")


if __name__ == "__main__":
    main()
