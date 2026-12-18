#!/usr/bin/env python3
"""Verify Debian container CLIs and optionally pull and run hello-world in LXE."""
import re
import time

from linux_gui import boot, check, parser, stage


def prepare(_root, opt):
    # The daemon listens only on this guest's UNIX socket. Avoid a bridge
    # because the official hello-world image needs no runtime network.
    (opt / "docker-test.sh").write_text("""#!/bin/sh
set -u
/usr/sbin/dockerd --storage-driver=vfs --iptables=false --bridge=none &
daemon=$!
trap 'kill "$daemon" 2>/dev/null || true' EXIT
for n in 1 2 3 4 5 6 7 8 9 10; do
    kill -0 "$daemon" 2>/dev/null || break
    docker info >/dev/null 2>&1 && break
    sleep 1
done
docker pull docker.io/library/hello-world
pull=$?
echo "docker pull status $pull"
docker run --pull never --rm docker.io/library/hello-world
run=$?
echo "docker run status $run"
test "$pull" = 0 && test "$run" = 0
""")


def main():
    cli = parser()
    cli.description = __doc__
    mode = cli.add_mutually_exclusive_group()
    mode.add_argument("--podman-offline", action="store_true",
                      help="run the previously pulled image in a prepared guest using private loopback")
    mode.add_argument("--hello-world", action="store_true",
                     help="also test both local runtimes with the official Docker Hub image")
    args = cli.parse_args()
    if args.podman_offline and not args.image:
        cli.error("--podman-offline requires --image with Podman and the official image already installed")
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    disk = args.image or stage(args, prepare)
    with boot(args, disk, install=not args.image, online=args.hello_world) as guest:
        tool = "lxe run /usr/bin/podman --storage-driver vfs"
        offline = tool + " run --pull never --rm --network none docker.io/library/hello-world"
        if args.podman_offline:
            out = guest.command(offline, 240)
            check(b"Hello from Docker!" in out, "missing Podman container greeting")
            print("Podman local image passed with --network none")
            return
        if not args.image:
            check(b"bootstrap complete" in guest.command("lxe setup", 1800), "LXE setup failed")
            guest.command("lxe apt install -y podman docker.io", 1200)
        for binary, marker in [
            ("bin/podman", rb"podman version [0-9]"),
            ("bin/docker", rb"Docker version [0-9]"),
            ("sbin/dockerd", rb"Docker version [0-9]"),
            ("bin/runc", rb"runc version [0-9]"),
            ("bin/containerd", rb"containerd github.com/containerd/containerd [0-9]"),
        ]:
            out = guest.command(f"lxe run /usr/{binary} --version")
            check(re.search(marker, out), f"missing version from {binary}")
        check(b"REPOSITORY" in guest.command(tool + " images"), "Podman image store unavailable")
        if not args.hello_world:
            print("CLI and image listing passed. Container execution remains unverified.")
            return
        failed = []
        for label, command in [
            ("docker pull/run", "lxe run /bin/sh /opt/docker-test.sh"),
            ("podman pull", tool + " pull docker.io/library/hello-world"),
            ("podman images", tool + " images"),
            ("podman run offline", offline),
            ("podman run default", tool + " run --pull never --rm docker.io/library/hello-world"),
        ]:
            print(command, flush=True)
            guest.enter(command)
            finished = guest.done.replace(b"code=0 ", rb"code=(\d+) ")
            out = guest.wait(finished, 240)
            status = int(re.search(finished, out)[1])
            if label == "docker pull/run":
                for step in (b"pull", b"run"):
                    match = re.search(rb"docker " + step + rb" status (\d+)", out)
                    code = int(match[1]) if match else None
                    print(f"docker {step.decode()} exited with {code}", flush=True)
                    if code != 0:
                        failed.append(f"docker {step.decode()}")
            else:
                print(f"{label} exited with {status}", flush=True)
            if status or ("run" in label and b"Hello from Docker!" not in out):
                failed.append(label)
            if label == "podman images" and b"docker.io/library/hello-world" not in out:
                failed.append("Podman local image")
            time.sleep(.65)
        check(not failed, "failed: " + ", ".join(failed))


if __name__ == "__main__":
    main()
