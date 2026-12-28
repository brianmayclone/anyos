"""A rented Linux computer: reach it with ssh, set it up and run tests on it.

It knows nothing about money or orders, see rent.py. The tests themselves run in
runner.py, which is copied there and goes on when this connection breaks.
"""
import json
import os
from pathlib import Path
import subprocess
import time

import book
import runner

HERE = Path(__file__).resolve().parent
FAR = os.environ.get("ANYOS_LAB_FAR", "/root/anyos-lab")
PAUSE = float(os.environ.get("ANYOS_LAB_PAUSE", 10))
# With serial numbers and addresses, so it is not for the public.
FACTS = """for word in "uname -a" "qemu-system-x86_64 --version" "lspci -nnk" "lsusb -t" "lsblk -o NAME,TRAN,SIZE,MODEL"; do
echo "== $word"; $word 2>&1; done
echo "== groups"; for d in /sys/kernel/iommu_groups/*/devices/*; do g=${d%/devices/*}; echo "${g##*/} ${d##*/}"; done | sort -n
echo "== board"; cat /sys/class/dmi/id/board_vendor /sys/class/dmi/id/board_name /sys/class/dmi/id/bios_version
echo "== iommu"; dmesg | grep -i -e dmar -e iommu"""


class Far:
    """A rented Linux computer, reached with the key that access.py made"""

    def __init__(self, entry):
        self.entry = entry
        self.host = "root@" + entry["address"]
        # Known hosts of the lab stay apart, rented addresses change owners.
        self.options = ["-o", "BatchMode=yes", "-o", "ConnectTimeout=10", "-o", f"IdentityFile={book.CONFIG / 'key'}", "-o", "StrictHostKeyChecking=accept-new",
                        "-o", f"UserKnownHostsFile={book.STATE / ('hosts-' + entry['name'])}"]

    def ssh(self, command, check=True):
        done = subprocess.run(["ssh", *self.options, self.host, command], capture_output=True, text=True)
        if check and done.returncode:
            raise SystemExit(f"{self.entry['name']} refused: {command[:80]}\n{done.stderr.strip()[-1500:]}")
        return done

    def copy(self, *paths, back=False):
        subprocess.run(["rsync", "-azS", "-e", "ssh " + " ".join(self.options), *paths], check=True)

    def restart(self):
        boot = "cat /proc/sys/kernel/random/boot_id"
        before = self.ssh(boot).stdout
        self.ssh("systemctl reboot", check=False)
        self.back(before)

    def back(self, before):
        end = time.monotonic() + 600
        while time.monotonic() < end:
            time.sleep(PAUSE)
            answer = self.ssh("cat /proc/sys/kernel/random/boot_id", check=False)
            if answer.returncode == 0 and answer.stdout != before:
                return
        raise SystemExit(f"The computer did not come back. Try: lab.py restart {self.entry['name']}")

    def fresh(self):
        """Restart Linux when a guest had the card since the last start."""
        if self.ssh(f"test -e {runner.USED}", check=False).returncode == 0:
            self.restart()

    def setup(self):
        """Linux with QEMU from the rescue system of Hetzner. The first disk is
        erased for it, NVMe before SATA. The others stay as they are."""
        installer = "/root/.oldroot/nfs/install/installimage"
        if self.ssh(f"test -x {installer}", check=False).returncode == 0:
            disks = json.loads(self.ssh("lsblk -J -d -b -o NAME,TYPE,TRAN,SIZE").stdout)["blockdevices"]
            disks = [d for d in disks if d["type"] == "disk" and d["tran"] in ("nvme", "sata")]
            if not disks:
                raise SystemExit("The computer has no disk that is known here")
            disk = min(disks, key=lambda d: (d["tran"] != "nvme", d["name"]))["name"]
            image = self.ssh("ls /root/images/Ubuntu-2404-*-amd64-base.tar.gz").stdout.split()[-1]
            print(f"Linux goes to {disk}")
            before = self.ssh("cat /proc/sys/kernel/random/boot_id").stdout
            self.ssh(f"export TERM=xterm; {installer} -a -n anyos-lab -r no -f no -t yes -d {disk} -i {image} "
                     "-p /boot:ext4:1G,/:ext4:all > /root/install.log 2>&1 || { tail -20 /root/install.log >&2; exit 1; }")
            self.ssh("systemctl reboot || reboot", check=False)
            # The new Linux has a new key. This is the only moment when it may change.
            (book.STATE / f"hosts-{self.entry['name']}").unlink(missing_ok=True)
            self.back(before)
        self.ssh("export DEBIAN_FRONTEND=noninteractive; apt-get -q update && apt-get -q install -y --no-install-recommends "
                 "qemu-system-x86 qemu-utils python3 rsync pciutils usbutils")
        self.ssh("mkdir -p /etc/default/grub.d && echo 'GRUB_CMDLINE_LINUX=\"$GRUB_CMDLINE_LINUX intel_iommu=on\"' "
                 "> /etc/default/grub.d/zz-anyos-lab.cfg && update-grub")
        self.restart()
        facts = book.STATE / f"facts-{self.entry['name']}.txt"
        facts.write_text(self.ssh(FACTS, check=False).stdout)
        facts.chmod(0o600)
        print(f"Ready. What the computer has: {facts}")

    def run(self, job, output):
        results = []
        self.ssh(f"mkdir -p {FAR}/files")
        self.copy(job["image"], f"{self.host}:{FAR}/image")
        self.copy(job["firmware"], f"{self.host}:{FAR}/firmware")
        self.copy(str(HERE / "runner.py"), *job["files"], f"{self.host}:{FAR}/files/")
        far = job | {"image": f"{FAR}/image", "firmware": f"{FAR}/firmware", "files_at": f"{FAR}/files", "work": FAR}
        for test in job["tests"]:
            self.fresh()
            here = output / "job.json"
            here.write_text(json.dumps(far | {"tests": [test]}))
            self.copy(str(here), f"{self.host}:{FAR}/job.json")
            # Goes on without this connection, the runner has its own deadline.
            self.ssh(f"cd {FAR} && rm -rf out && setsid nohup python3 files/runner.py job.json out "
                     "> runner.log 2>&1 < /dev/null &")
            end = time.monotonic() + min(test.get("timeout", 120), runner.LONGEST) + 180
            while self.ssh(f"test -e {FAR}/out/result.json", check=False).returncode:
                if time.monotonic() > end or self.ssh("pgrep -f files/runner.py", check=False).returncode == 1 \
                        and self.ssh(f"test -e {FAR}/out/result.json", check=False).returncode == 1:
                    raise SystemExit("No result. The computer said:\n" + self.ssh(f"tail -20 {FAR}/runner.log", check=False).stdout)
                time.sleep(5)
            self.copy(f"{self.host}:{FAR}/out/", f"{output}/")
            results += json.loads((output / "result.json").read_text())
        (output / "result.json").write_text(json.dumps(results, indent=1) + "\n")
        return results
