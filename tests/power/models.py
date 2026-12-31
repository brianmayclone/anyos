"""Compare the power and sensor model tests on the host and in one LXE guest."""
import json
from pathlib import Path
import re
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[2]
PROBES = {"thermal": 6, "monitor": 3, "policy": 11}


def build(directory):
    obj = directory / "edge.o"
    subprocess.run(["cc", "-std=c11", "-DTEST_THERMAL_INVENTORY", "-c",
                    ROOT / "tests/drivers/amd_temperature.c", "-o", obj], check=True)
    for name in PROBES:
        extra = ["--cfg", "amd_edge", "-C", f"link-arg={obj}"] if name == "thermal" else []
        subprocess.run(["rustc", "--edition=2021", "--test", "-C", "target-feature=+crt-static",
                        *extra, ROOT / f"tests/power/{name}.rs", "-o", directory / name], check=True)


def require(condition, message):
    if not condition:
        raise RuntimeError(message)


def host_names(data, count):
    names = re.findall(rb"(?m)^test ([\w:]+) \.\.\. ok$", data)
    require(len(names) == len(set(names)) == count, "Unexpected host test list")
    return names


def verify(data, name, names):
    # Rust starts one LXE child per test. Its exit log can trail the result.
    starts = list(re.finditer(rb"spawn: '/System/var/lxe/rootfs/opt/" + re.escape(name.encode())
                              + rb"' -> T(\d+) ", data))
    require(len(starts) == 1, f"{name} spawn count")
    start = starts[0]
    exits = list(re.finditer(rb"lxe exit: tid=" + start[1] + rb" parent=\d+ code=(\S+) ", data))
    require(len(exits) == 1 and exits[0][1] == b"0", f"{name} parent exit")
    body = data[start.end():exits[0].start()]
    body = re.sub(rb"\x1b(?:\[[0-9;]*m|\(B)", b"", body).replace(b"\r", b"")
    # Verify exit records before removing them from interleaved stdout.
    child = re.compile(rb"\[\d+\] lxe exit: tid=(\d+) parent=" + start[1]
                       + rb" code=(\S+) waiter=\d+(?: children_killed=0)?\n")
    children = list(child.finditer(body))
    ids = {c[1] for c in children}
    require(len(children) == len(ids) == len(names) and start[1] not in ids, f"{name} child count")
    require(all(c[2] == b"0" for c in children), f"{name} child exit")
    require(body.count(b"lxe exit:") == len(children), f"{name} unexpected exit")
    for c in children:
        fork = b"lxe fork-child: tid=" + c[1] + b" returning "
        require(fork in body[:c.start()], f"{name} exit before fork")
    body = child.sub(b"", body)
    # A filesystem commit can interrupt even the newline after a result.
    # Strip only complete records, keeping unexpected serial output visible.
    body = re.sub(rb"\[\d+\] \[exfat-commit\] path=/[^\n]*? size=\d+ "
                  rb"entry_dirty=(?:true|false) durable=(?:true|false)\n", b"", body)
    tests = list(re.finditer(rb"(?m)^test ([\w:]+) \.\.\. ", body))
    require([t[1] for t in tests] == names, f"{name} test names")
    summary = f"test result: ok. {len(names)} passed; 0 failed; 0 ignored; 0 measured; 0 filtered out;"
    require(body.count(b"test result:") == 1 and summary.encode() in body, f"{name} summary")
    ends = [t.start() for t in tests[1:]] + [body.index(summary.encode())]
    for test, end in zip(tests, ends):
        section = body[test.end():end]
        forks = re.findall(rb"lxe fork-child: tid=(\d+) returning ", section)
        require(len(forks) == 1 and forks[0] in ids, f"{test[1]} child identity")
        ids.remove(forks[0])
        require(re.findall(rb"(?m)^(ok|FAILED|ignored)$", section) == [b"ok"],
                f"{test[1]} result")
    return start[1]


def main():
    sys.path.insert(0, str(ROOT / "tests/compat"))
    from common_base import overlay
    from linux_gui import boot, parser
    from run import guest_diagnostics

    args = parser().parse_args()
    base = args.build.resolve()
    print("Baseline", json.loads((base / "manifest.json").read_text())["commit"])
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    names = {}
    with tempfile.TemporaryDirectory(dir=args.output) as tmp:
        folder = Path(tmp)
        build(folder)
        for name, count in PROBES.items():
            output = subprocess.check_output([folder / name, "--test-threads=1"])
            (args.output / f"{name}.log").write_bytes(output)
            names[name] = host_names(output, count)
        disk = folder / "models.qcow2"
        overlay(base, disk, [(folder / n, f"/System/var/lxe/rootfs/opt/{n}") for n in PROBES])
        with boot(args, disk, fresh=True, cpus=2) as guest:
            for name in PROBES:
                guest.command(f"lxe run /opt/{name} --test-threads=1", expected_status=0)
        data = guest.log.read_bytes()
    diagnostics = guest_diagnostics(data)
    require(not diagnostics, f"Guest diagnostics {diagnostics}")
    for name in PROBES:
        print("PASS", name, verify(data, name, names[name]), len(names[name]))


if __name__ == "__main__":
    main()
