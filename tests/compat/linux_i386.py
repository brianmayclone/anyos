#!/usr/bin/env python3
"""Exercise real Linux i386 ELF images in an offline anyOS snapshot."""
from pathlib import Path
import re
import shutil
import subprocess

from linux_gui import HERE, boot, parser, stage
from run import check


def prepare(root, opt, glibc):
    obj = root.parent / "i386.o"
    subprocess.run(["nasm", "-f", "elf32", HERE / "linux_i386.asm", "-o", obj], check=True)
    subprocess.run(["ld", "-melf_i386", "-nostdlib", obj, "-o", opt / "elf32"], check=True)
    subprocess.run(["cc", "-m32", "-msse2", "-O2", "-ffreestanding", "-fno-stack-protector",
                    "-fno-pie", "-no-pie", "-fomit-frame-pointer", "-mstackrealign",
                    "-nostdlib", "-static", HERE / "linux_signal32.c", "-o", opt / "signal32"],
                   check=True)
    for bits in (32, 64):
        for source, prefix in (("ppoll", "pp"), ("ifconf", "if"), ("splice", "sp"),
                               ("beneath", "bn"), ("ioprio", "iop"), ("pidwait", "pw"),
                               ("ip_options", "ipo")):
            subprocess.run(["cc", f"-m{bits}", "-O2", "-ffreestanding", "-fno-stack-protector",
                            "-fno-pie", "-no-pie", "-fomit-frame-pointer", "-mstackrealign",
                            "-nostdlib", "-static", HERE / f"linux_{source}.c", "-o", opt / f"{prefix}{bits}"],
                           check=True)
    subprocess.run(["cc", "-static", "-O2", HERE / "linux_splice_wait.c", "-o", opt / "spwait"], check=True)
    subprocess.run(["cc", "-static", "-O2", HERE / "linux_pts_attrs.c", "-o", opt / "attrs"], check=True)
    if not glibc:
        return
    lib = opt.parent / "lib"
    multiarch = lib / "i386-linux-gnu"
    multiarch.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(glibc / "ld-linux.so.2", lib / "ld-linux.so.2")
    shutil.copyfile(glibc / "libc.so.6", multiarch / "libc.so.6")
    (opt.parent / "tmp").mkdir(exist_ok=True)
    repo = HERE.parents[1]
    subprocess.run(["clang", "-O2", "-ffreestanding", "-fno-stack-protector", "-fno-pie",
                    "-mno-red-zone", "-I", repo / "include", "-c", HERE / "native-route.c",
                    "-o", obj], check=True)
    subprocess.run(["ld.lld", "-T", repo / "libs/stdlib/link.ld", "--oformat=binary",
                    obj, "-o", root / "System/bin/routetest"], check=True)
    for source, native, compat in (("linux_i386.c", "space64", "pie32"),
                                   ("linux_accept4.c", "accept64", "accept32"),
                                   ("linux_route.c", "route64", "route32"),
                                   ("linux_proc_tcp.c", "ptcp64", "ptcp32"),
                                   ("linux_auxv.c", "aux64", "aux32"),
                                   ("linux_close_range.c", "close64", "close32"),
                                   ("linux_fork_fd.c", "forkfd64", "forkfd32"),
                                   ("linux_schedule.c", "sched64", "sched32"),
                                   ("linux_dup.c", "dup64", "dup32"),
                                   ("linux_sysinfo.c", "info64", "info32"),
                                   ("linux_futex_time.c", "ftime64", "ftime32"),
                                   ("linux_semctl.c", "sem64", "sem32"),
                                   ("linux_ptmx.c", "ptmx64", "ptmx32"),
                                   ("linux_timerfd.c", "timer64", "timer32"),
                                   ("linux_devfd.c", "devfd64", "devfd32"),
                                   ("linux_fifo.c", "fifo64", "fifo32"),
                                   ("linux_packet.c", "packet64", "packet32"),
                                   ("linux_memfd.c", "mem64", "mem32"),
                                   ("linux_modes.c", "modes64", "modes32"),
                                   ("linux_ofd.c", "ofd64", "ofd32"),
                                   ("linux_pdeathsig.c", "death64", "death32"),
                                   ("linux_robust.c", "robust64", "robust32"),
                                   ("linux_pselect.c", "ps64", "ps32")):
        subprocess.run(["cc", "-static", "-O2", HERE / source, "-o", opt / native], check=True)
        subprocess.run(["cc", "-m32", "-fPIE", "-ffreestanding", "-fno-stack-protector",
                        "-c", HERE / source, "-o", obj], check=True)
        subprocess.run(["ld", "-melf_i386", "-pie", "-rpath-link", glibc,
                        "--dynamic-linker", "/lib/ld-linux.so.2", "-o", opt / compat,
                        obj, glibc / "libc.so.6"], check=True)
    # This one needs the headers of the C library, so it is for one ABI only.
    subprocess.run(["cc", "-static", "-O2", HERE / "linux_reopen_fd.c", "-o", opt / "reopen64"], check=True)


def main():
    cli = parser()
    cli.add_argument("--glibc", type=Path, help="Debian i386 directory containing ld-linux.so.2 and libc.so.6")
    args = cli.parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    disk = args.image or stage(args, lambda root, opt: prepare(root, opt, args.glibc))
    with boot(args, disk, fresh=not args.image) as guest:
        for mode, marker in (("", b"LXE_PTS_ATTRS_ROOT_OK"), ("--user ", b"LXE_PTS_ATTRS_USER_OK")):
            check(marker in guest.command("lxe run " + mode + "/opt/attrs"),
                  "Unix98 slave permissions and ownership failed")
        print("PASS Unix98 slave permissions for root and a regular user")
        for mode in ("", "--user "):
            result = guest.command("lxe run " + mode + "/opt/elf32 test", expected_status=37)
            check(b"LXE_I386_OK" in result, "i386 startup, syscall or child-process probe failed")
        print("PASS ELF32 launch, execve, clock_nanosleep, fork, clone, TIDs, inherited sockets and wait")
        check(b"LXE_SIGNAL32_OK" in guest.command("lxe run --user /opt/signal32"),
              "i386 alternate stack, mask, sigcontext or rt_sigreturn failed")
        print("PASS i386 alternate stack, fault recovery, siginfo and SIMD restoration")
        for program, marker in (("pp64", b"LXE_PPOLL_AMD64_OK"), ("pp32", b"LXE_PPOLL_I386_OK")):
            check(marker in guest.command("lxe run --user /opt/" + program),
                  program + " ppoll readiness, timeout or mask probe failed")
        print("PASS raw ppoll x86-64, i386 time32/time64, pipe readiness, timeouts and signal masks")
        check(b"BLOCK_OK" in guest.command("lxe run --user /opt/spwait"), "blocking pipe transfers failed")
        for bits in (32, 64):
            check(b"LXE_SPLICE_OK" in guest.command(f"lxe run --user /opt/sp{bits}"),
                  f"{bits}-bit pipe splice or tee failed")
            check(b"LXE_IFCONF_OK" in guest.command(f"lxe run --user /opt/if{bits}"),
                  f"{bits}-bit network device enumeration failed")
        print("PASS IPv4 interface ioctls, short buffers and compat layout")
        for bits in (32, 64):
            check(b"LXE_IP_OPTIONS_OK" in guest.command(f"lxe run --user /opt/ipo{bits}"),
                  f"{bits}-bit IP_OPTIONS query failed")
        print("PASS empty IPv4 options on TCP, UDP and accepted loopback sockets")
        for bits in (32, 64):
            check(b"LXE_BENEATH_OK" in guest.command(f"lxe run --user /opt/bn{bits}"),
                  f"{bits}-bit constrained directory lookup failed")
        print("PASS openat2 direct children, links and renamed parents on both ABIs")
        for bits in (32, 64):
            check(b"LXE_IOPRIO_OK" in guest.command(f"lxe run --user /opt/iop{bits}"),
                  f"{bits}-bit I/O priority query failed")
        print("PASS default process I/O priority, missing PID and invalid selector")
        for bits in (32, 64):
            check(b"LXE_PIDWAIT_OK" in guest.command(f"lxe run --user /opt/pw{bits}"),
                  f"{bits}-bit waitid via process descriptors failed")
        print("PASS pidfd waits, child selection, nonblocking status and reaping")
        if args.glibc:
            for program in ("dup32", "dup64"):
                check(b"LXE_DUP_OK" in guest.command("lxe run --user /opt/" + program),
                      program + " non-atomic descriptor replacement or incorrect flags")
            print("PASS dup, dup2, dup3 and F_DUPFD_CLOEXEC on shared descriptor tables")
            for program in ("info32", "info64"):
                check(b"LXE_SYSINFO_OK" in guest.command("lxe run --user /opt/" + program),
                      program + " sysinfo layout, uptime or memory accounting failed")
            print("PASS sysinfo, /proc/meminfo and read-only buffer checks on both ABIs")
            for program in ("ftime32", "ftime64"):
                check(b"LXE_FUTEX_TIME_OK" in guest.command("lxe run --user /opt/" + program),
                      program + " absolute futex timeout precision failed")
            print("PASS absolute futex deadlines on i386 time32/time64 and x86-64")
            for program in ("sem32", "sem64"):
                check(b"LXE_SEMCTL_OK" in guest.command("lxe run --user /opt/" + program),
                      program + " SysV semaphore waiter counts or cleanup failed")
            print("PASS semaphore waiter counts, vector retries, timeout and removal on both ABIs")
            for program in ("accept32", "accept64"):
                check(b"LXE_ACCEPT4_OK" in guest.command("lxe run --user /opt/" + program),
                      program + " accept4 flags or peer credentials failed")
            print("PASS accept4, truncated addresses and SO_PEERCRED on i386 and x86-64")
            for program in ("route32", "route64"):
                check(b"LXE_ROUTE_OK" in guest.command("lxe run --user /opt/" + program),
                      program + " netlink bind, readiness or route dump failed")
            check(b"NATIVE_ROUTE_OK" in guest.command("routetest"), "netlink interface notifications")
            print("PASS route multicast filters, duplicated fds and native IPv4/IPv6 changes")
            for program in ("ptcp32", "ptcp64"):
                check(b"LXE_PROC_TCP_OK" in guest.command("lxe run --user /opt/" + program),
                      program + " TCP table address, state, UID or socket inode mismatch")
            print("PASS IPv4 and IPv6 procfs TCP tables on i386 and x86-64")
            for program in ("devfd32", "devfd64"):
                check(b"LXE_DEVFD_OK" in guest.command("lxe run --user /opt/" + program),
                      program + " /dev/fd pipe and standard stream aliases failed")
            print("PASS numbered pipe and standard stream aliases on i386 and x86-64")
            out = guest.command("lxe run --user /opt/reopen64")
            check(b"linux_reopen_fd: container ok" in out and b"linux_reopen_fd: PASS" in out,
                  "open files reached again by their number failed")
            print("PASS open files reached again by their number, also in a private root")
            for program in ("close32", "close64"):
                check(b"LXE_CLOSE_RANGE_OK" in guest.command("lxe run --user /opt/" + program),
                      program + " close_range or CLOEXEC across exec failed")
            print("PASS close_range, shared table safety and CLOEXEC across exec on both ABIs")
            for program in ("forkfd32", "forkfd64"):
                check(b"LXE_FORK_FD_OK" in guest.command("lxe run --user /opt/" + program, 60),
                      program + " fork lost a file during concurrent descriptor reuse")
            print("PASS fork with concurrent descriptor close and reuse on both ABIs")
            for program in ("fifo32", "fifo64"):
                check(b"LXE_FIFO_OK" in guest.command("lxe run --user /opt/" + program),
                      program + " named FIFO creation, readiness, unlink or rendezvous failed")
            print("PASS named FIFO nonblocking I/O, poll, unlink and independent opens on both ABIs")
            for program in ("mem32", "mem64"):
                check(b"LXE_MEMFD_OK" in guest.command("lxe run --user /opt/" + program),
                      program + " anonymous files, mapping lifetime or seal enforcement failed")
            print("PASS memfd_create, sealed writes and mmap lifetime on i386 and x86-64")
            for program in ("packet32", "packet64"):
                check(b"LXE_PACKET_OK" in guest.command("lxe run --user /opt/" + program),
                      program + " pipe2 packet mode, truncation or vector I/O failed")
            print("PASS packet pipes, write splitting, short reads and vectored I/O on both ABIs")
            for program in ("ofd32", "ofd64"):
                check(b"LXE_OFD_OK" in guest.command("lxe run --user /opt/" + program),
                      program + " OFD byte-range locking or fd lifetime failed")
            print("PASS OFD range locking, independent opens, fork and dup on i386 and x86-64")
            for program in ("death32", "death64"):
                output = guest.command("lxe run --user /opt/" + program)
                check(b"LXE_SUBREAPER_OK" in output, program + " orphan adoption failed")
                check(b"LXE_PDEATHSIG_OK" in output,
                      program + " parent-death signal delivery, fork or exec failed")
            print("PASS PR_SET_CHILD_SUBREAPER, nested adoption, SIGKILL and zombie wait on both ABIs")
            print("PASS PR_SET_PDEATHSIG, default actions and signalfd sender on both ABIs")
            for program in ("robust32", "robust64"):
                check(b"LXE_ROBUST_OK" in guest.command("lxe run --user /opt/" + program),
                      program + " robust futex list or owner death failed")
            print("PASS robust futex lists, shared wake and pthread owner death on both ABIs")
            for program in ("aux32", "aux64"):
                check(b"LXE_AUXV_OK" in guest.command("lxe run --user /opt/" + program),
                      program + " auxiliary vector, fork or exec identity failed")
            print("PASS i386 and x86-64 ELF auxiliary vectors, fork isolation and exec filename")
            for program in ("modes32", "modes64"):
                check(b"LXE_MODES_OK" in guest.command("lxe run --user /opt/" + program),
                      program + " creation, umask, mode or rename failed")
            print("PASS i386 and x86-64 creation modes, umask, fchmodat and rename")
            for program in ("sched32", "sched64"):
                check(b"LXE_SCHEDULE_OK" in guest.command("lxe run --user /opt/" + program),
                      program + " SCHED_BATCH, permissions or inheritance failed")
            print("PASS i386 and x86-64 batch policy, fork and per-thread scheduler state")
            for program in ("ptmx32", "ptmx64"):
                check(b"LXE_PTMX_OK" in guest.command("lxe run --user /opt/" + program),
                      program + " Unix98 terminal endpoint probe failed")
            print("PASS i386 and x86-64 PTY lock, termios, forwarding and last close")
            for program in ("timer32", "timer64"):
                check(b"LXE_TIMERFD_OK" in guest.command("lxe run --user /opt/" + program),
                      program + " timerfd, periodic counters or readiness probe failed")
            print("PASS i386 and x86-64 timerfd, periodic counts, poll and edge-triggered epoll")
            for program, marker in (("ps64", b"LXE_PSELECT_AMD64_OK"),
                                    ("ps32", b"LXE_PSELECT_I386_OK")):
                check(marker in guest.command("lxe run --user /opt/" + program),
                      "pselect6 readiness, timeout or mask probe failed")
            print("PASS pselect6 x86-64, i386 time32/time64, fd_set bounds and signal masks")
            baseline = guest.command("lxe run --user /opt/space64")
            result = guest.command("lxe run --user /opt/pie32")
            check(b"LXE_I386_LIBC_OK" in result, "i386 dynamic linking, fork, pthread or TLS failed")
            pattern = rb"LXE_SPACE_OK (\d+) (\d+) (\d+)"
            native, compat = re.search(pattern, baseline), re.search(pattern, result)
            check(native and compat and native.groups()[:2] == compat.groups()[:2],
                  "statvfs64 geometry differs between x86-64 and i386")
            print("PASS sendmmsg partial batches, sendmsg/recvmsg vectors, SCM_RIGHTS and SCM_CREDENTIALS on both ABIs")
            print("PASS IPv4 IP_RECVERR and local MTU errors via MSG_ERRQUEUE on both ABIs")
            print("PASS glibc statvfs64 and fstatvfs64 on both Linux ABIs")
            print("PASS i386 symlink, symlinkat, readlinkat and relative target resolution")
            print("PASS i386 PT_INTERP, glibc fork, pthread_create/join, shared heap and private TLS")
            print("PASS i386 GS selector across 20 amd64 exec and i386 pthread cycles")


if __name__ == "__main__":
    main()
