#!/usr/bin/env python3
"""Debug 64-bit and 32-bit Linux programs in anyOS with the GDB of the host."""
import os
import re
import socket
import subprocess
import tempfile
import time
from pathlib import Path

from authorization import build_program
from linux_gui import HERE, boot, parser, stage
from run import check

PORT = 2345
# Only this computer reaches the port of dbgserver, so debugger_relay.rs passes on.
RELAY = 2346
# The answers of GDB depend on the language.
ENGLISH = {**os.environ, "LC_ALL": "C", "LANGUAGE": ""}


def prepare(build_folder):
    def add(root, opt):
        build(opt)
        with tempfile.TemporaryDirectory(dir=build_folder) as work:
            build_program(build_folder, Path(work), root / "System/bin/debugger_relay", HERE / "debugger_relay.rs")
    return add


def build(folder):
    subprocess.run(["cc", "-g", "-O0", "-static", "-pthread", HERE / "debuggee.c",
                    "-o", folder / "debug64"], check=True)
    subprocess.run(["cc", "-m32", "-msse2", "-mfpmath=sse", "-g", "-O0", "-static", "-nostdlib",
                    "-ffreestanding", "-fno-stack-protector", "-fno-pie", "-no-pie",
                    HERE / "debuggee32.c", "-o", folder / "debug32"], check=True)
    subprocess.run(["cc", "-g", "-O0", "-static", "-pthread", HERE / "debugwatch.c",
                    "-o", folder / "debugwatch"], check=True)


def gdb(program, port, commands):
    """Every command prints its number first, so that answers can be told apart."""
    line = ["gdb", "-nx", "-batch", "-ex", "set confirm off", "-ex", "set pagination off",
            "-ex", "set debuginfod enabled off", "-ex", f"target remote 127.0.0.1:{port}"]
    for number, command in enumerate(commands):
        line += ["-ex", f"echo \\n@{number}@", "-ex", command]
    done = subprocess.run([*line, program], stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                          text=True, timeout=90, env=ENGLISH)
    parts = re.split(r"\n@\d+@", done.stdout)
    check(len(parts) == len(commands) + 1, "GDB stopped early:\n" + done.stdout)
    return list(zip(commands, parts[1:]))


def expect(steps, program, port):
    answers = gdb(program, port, [command for command, _ in steps])
    for (command, answer), (_, pattern) in zip(answers, steps):
        check(re.search(pattern, answer, re.S),
              f"{command}: expected {pattern!r}, got {answer!r}")


def answers(port):
    """Whether dbgserver replies to a first question."""
    with socket.create_connection(("127.0.0.1", port), 5) as client:
        client.settimeout(5)
        try:
            client.sendall(b"+$?#3f")
            return bool(client.recv(16))
        except OSError:
            return False


def serve(guest, options):
    guest.enter(f"dbgserver --port {PORT} {options}")
    guest.wait(rb"lxe run|dbgserver", 20)
    # The program is stopped before its first instruction once this is reached.
    time.sleep(3)


def end_of_the_server(guest, program, port):
    """The server is killed while the program stands at its fault."""
    def runs(expected):
        guest.enter("ps | grep debug32")
        # 0 when grep found it, 1 when not
        code = b"0" if expected else b"1"
        guest.wait(rb"bin/grep' -> T(\d+)[\s\S]*?exit: tid=\1 parent=\d+ code=" + code + rb"\b", 20)

    serve(guest, "--linux debug32 /System/bin/lxe run /opt/debug32 &")
    with subprocess.Popen(["gdb", "-nx", "-batch", "-ex", "set debuginfod enabled off",
                           "-ex", f"target remote 127.0.0.1:{port}", "-ex", "break 26",
                           "-ex", "continue", "-ex", "set var code = 100", "-ex", "continue",
                           "-ex", "shell sleep 60", program],
                          stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True,
                          env=ENGLISH) as client:
        try:
            seen = ""
            while "SIGSEGV" not in seen:
                line = client.stdout.readline()
                check(line, "the program did not reach its fault:\n" + seen)
                seen += line
            runs(True)
            guest.enter("killall dbgserver")
            time.sleep(3)
            runs(False)
        finally:
            client.kill()


def main():
    args = parser().parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    disk = args.image or stage(args, prepare(args.build.resolve()))
    build(args.output)
    with socket.socket() as free:
        free.bind(("127.0.0.1", 0))
        port = free.getsockname()[1]
        with socket.socket() as other:
            other.bind(("127.0.0.1", 0))
            direct = other.getsockname()[1]

    def forward(command):
        command[command.index("-netdev") + 1] += f",hostfwd=tcp:127.0.0.1:{port}-:{RELAY},hostfwd=tcp:127.0.0.1:{direct}-:{PORT}"
        return command

    args.adjust_qemu = forward
    with boot(args, disk, fresh=not args.image) as guest:
        guest.enter("debugger_relay &")
        guest.wait(b"RELAY_READY", 20)
        serve(guest, "--linux debug64 /System/bin/lxe run /opt/debug64 word")
        check(not answers(direct), "another computer reached dbgserver")
        print("PASS other computers cannot connect", flush=True)
        expect([
            ("info registers rip cs", r"rip .*<_start>.*cs +0x2b"),
            ("break compute if b == 10", r"Breakpoint 1 at"),
            ("continue", r"compute \(a=2, b=10\)"),
            ("bt", r"#1 .* in main \(argc=2"),
            ("info threads", r"\* 1 .*\n +2 .*\n +3 "),
            ("next", r"int sum = 0"),
            ("next", r"for \(int i"),
            ("print p", r'x = 2, y = 10, name = 0x\w+ "corner"'),
            ("finish", r"Value returned is .* = 39"),
            ("delete", r""),
            # The child is not debugged and must not meet the breakpoint.
            ("break compute", r"Breakpoint \d"),
            ("continue", r"compute \(a=39, b=7\)"),
            ("continue", r"SIGSEGV.*volatile int \*\)16 = 1"),
            ("continue", r"exited with code 052"),
        ], args.output / "debug64", port)
        print("PASS x86-64 breakpoints, conditions, threads, fork, caught fault and exit code", flush=True)
        time.sleep(1)
        serve(guest, "--linux debug32 /System/bin/lxe run /opt/debug32")
        expect([
            ("info registers eip esp cs", r"eip .*<_start>.*cs +0x1b"),
            ("info auxv", r"AT_ENTRY .*AT_RANDOM "),
            ("break compute", r"Breakpoint 1 at"),
            ("continue", r"compute \(a=1, b=10\)"),
            ("bt", r"#1 .* in _start \(\)"),
            ("next", r"int sum = 0"),
            ("next", r"for \(int i"),
            ("print p", r'x = 1, y = 10, name = 0x\w+ "corner"'),
            ("set var $xmm3.v4_int32[1] = 77", r""),
            ("print $xmm3.v4_int32[1]", r"= 77"),
            ("finish", r"Value returned is .* = 36"),
            ("print $ecx = 5", r"= 5"),
            ("print $ecx", r"= 5"),
            ("next", r"done"),
            ("set var code = 100", r""),
            ("continue", r"SIGSEGV.*volatile int \*\)16 = 1"),
            ("continue", r"terminated with signal SIGSEGV"),
        ], args.output / "debug32", port)
        print("PASS i386 registers, auxiliary vector, breakpoints, SSE, stepping, fault and end by it", flush=True)
        time.sleep(1)
        end_of_the_server(guest, args.output / "debug32", port)
        print("PASS a crashed program ends with the debugger it waits for", flush=True)
        time.sleep(1)
        serve(guest, "--linux debugwatch /System/bin/lxe run /opt/debugwatch")
        expect([
            ("break mark", r"Breakpoint 1 at"),
            ("watch total", r"Hardware watchpoint 2: total"),
            ("continue", r"Old value = 0.*New value = 1.*add \(n=1\)"),
            # Writing the same value again is no change.
            ("continue", r"Old value = 1.*New value = 3.*add \(n=2\)"),
            ("continue", r"Breakpoint 1, mark \(n=1\)"),
            ("watch shared", r"Hardware watchpoint 3"),
            ("continue", r"Old value = 0.*New value = 5.*writer \("),
            ("continue", r"mark \(n=2\)"),
            ("delete 3", r""),
            ("watch delivered", r"Hardware watchpoint 4"),
            # The kernel writes it.
            ("continue", r"Old value = 0.*New value = 77"),
            ("continue", r"mark \(n=3\)"),
            ("awatch selector", r"Hardware access .* watchpoint 5"),
            ("watch place.x", r"(?i)hardware watchpoint 6"),
            ("continue", r"Value = 35.*late_syscall \(stack="),
            ("continue", r"Value = 35.*late_syscall \(stack=18446744071564165120\)"),
            ("continue", r"Value = 35.*late_syscall \(stack=16\)"),
            # The processor forgets the access before INT.
            ("continue", r"mark \(n=4\)"),
            ("delete 4 5 6", r""),
            ("watch place", r"Hardware watchpoint 7"),
            ("continue", r"x = 0, y = 0.*x = 0, y = 9"),
            ("delete", r""),
            ("continue", r"exited with code 052"),
        ], args.output / "debugwatch", port)
        print("PASS watched memory: program, thread, kernel, late exceptions, fork", flush=True)


if __name__ == "__main__":
    main()
