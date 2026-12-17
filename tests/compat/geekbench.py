#!/usr/bin/env python3
"""Exercise the Linux Geekbench 7 CLI in a network-restricted QEMU snapshot."""
import re
from linux_gui import boot, parser
from run import check


def cpu_result(output):
    # Only expose the public result. The subsequent profile claim URL is private.
    link = re.search(rb"https://browser[.]geekbench[.]com/v\d+/cpu/\d+(?=\s)", output)
    check(link and output.endswith(b"code=0 "), "upload failed, see the serial log")
    scores = []
    for label in (b"Single-Core", b"Multi-Core"):
        match = re.search(label + rb" Score\s+(\d+)", output)
        check(match and int(match[1]) > 0, f"missing {label.decode()} score")
        scores.append(int(match[1]))
    return link[0].decode(), *scores


def main():
    cli = parser()
    runs = cli.add_mutually_exclusive_group()
    runs.add_argument("--cpu", action="store_true", help="run the full CPU workload")
    runs.add_argument("--gpu", action="store_true", help="run on the first Vulkan device shown by --gpu-list")
    cli.add_argument("--upload", action="store_true",
                     help="allow publication of results and system information to Geekbench Browser")
    args = cli.parse_args()
    if args.upload and not (args.cpu or args.gpu):
        cli.error("--upload requires --cpu or --gpu")
    if not args.image:
        cli.error("--image must name a test disk with LXE and Geekbench 7 installed")
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    if args.upload:
        # QEMU opens this file before we can filter the private claim link.
        # Only the public result link belongs in the test summary.
        (args.output / "verify.log").touch(mode=0o600, exist_ok=False)
    with boot(args, args.image, online=args.upload) as guest:
        out = guest.command("lxe geekbench")
        for marker in (b"Geekbench 7.", b"Operating System", b"Memory Information"):
            check(marker in out, f"missing {marker!r} in system information")
        print("PASS Geekbench --sysinfo", flush=True)
        if args.gpu:
            devices = guest.command("lxe geekbench --gpu-list")
            devices = re.sub(rb"\x1b\[[0-9;]*m", b"", devices)
            rows = [line for line in devices.splitlines() if re.match(rb"\|\s*\d+\s*\|", line)]
            check(rows, "Geekbench did not find a compute device")
            for row in rows:
                print(row.decode(errors="replace"), flush=True)
            guest.enter("lxe geekbench --gpu")
            out = guest.wait(guest.done.replace(b"code=0", rb"code=\d+"), 1800)
            check(b"EXCEPTION:" not in out and b"wait failed" not in out, "unexpected process failure")
            check(b"Running " in out and b"Uploading results" in out, "incomplete GPU workload")
            if args.upload:
                link = re.search(rb"https://browser[.]geekbench[.]com/v\d+/\w+/\d+(?=\s)", out)
                check(link and out.endswith(b"code=0 "), "upload failed, see the serial log")
                print("PASS compute results", link[0].decode())
            else:
                check(b"console_upload_failed" in out, "expected the upload to fail offline")
                print("PASS compute workload completed, upload blocked")
            return
        if not args.cpu:
            return

        # The free edition automatically attempts to publish the result.
        # Unless explicitly requested, QEMU blocks this at the network boundary.
        guest.enter("lxe geekbench --cpu")
        out = guest.wait(guest.done.replace(b"code=0", rb"code=\d+"), 1200)
        single, sep, multi = out.partition(b"Multi-Core")
        check(b"Single-Core" in single and sep, "missing benchmark phases")
        for phase, log, minimum in (("single", single, 16), ("multi", multi, 8)):
            count = len(re.findall(rb"Running [A-Za-z]", log))
            check(count >= minimum, f"only {count} {phase}-core tasks ran")
        check(b"EXCEPTION:" not in out and b"wait failed" not in out, "unexpected process failure")
        if args.upload:
            link, single_score, multi_score = cpu_result(multi)
            print(f"PASS Single-Core {single_score}, Multi-Core {multi_score} {link}")
        else:
            check(b"Uploading results" in multi and b"console_upload_failed" in multi,
                  "expected the offline guest to complete the workloads and fail to upload")
            print("PASS all CPU tasks completed, upload blocked")


if __name__ == "__main__":
    main()
