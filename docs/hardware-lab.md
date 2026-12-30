# Hardware Lab

Most graphics drivers of anyOS were only checked against models. The lab tries
them on real cards: in a computer that is rented for some days, or in an own
one. `scripts/lab/lab.py` brings an image there, starts it, collects the serial
log and a picture, and ends everything again.

**State, December 28, 2026:** the whole way works with guests on the
development computer, including the way through SSH with a stand-in for the
rented computer. The web service of Hetzner was only checked against a model of
its documented answers. No computer has been rented and no card was handed to a
guest yet.

## How a test runs

The rented computer runs Linux. anyOS runs there in QEMU/KVM and gets the card
through VFIO. This way the serial log always arrives, and a guest that stopped
does not take the computer with it. Services that only rent containers, or
virtual machines with their own images, are of no use: the driver needs the
card itself.

```sh
python3 scripts/lab/lab.py run job.json --output build/lab            # here, without a card
python3 scripts/lab/lab.py run job.json --on skylake --output build/lab
```

`job.json` names the image, the devices and the tests. Paths start at its folder:

```json
{"image": "anyos.img", "devices": ["0000:00:02.0"], "files": ["vfct.bin"],
 "tests": [{"name": "start", "expect": "a line of the serial log", "fail": "another one",
            "timeout": 120, "qemu": ["-acpitable", "file=@files/vfct.bin"]}]}
```

Every test gets a folder with `serial.log`, `screen.png` and `qemu.log`.
`result.json` holds the results. The picture is the one of the virtual screen.
What a card shows on its own connector can only be seen with the remote console
of the provider.

- All devices of an IOMMU group have to be named, otherwise the test does not start.
- With a card the power button of the guest is pressed for up to 90 seconds.
  Without a desktop anyOS reacts to it from the second minute on. A guest is only
  ended hard after that, which can leave a card unusable until the next start.
- After a guest had a card, Linux restarts before the next test.
- While a guest has a device, a timer of the rented Linux restarts it if anything
  hangs. `host.log` next to `serial.log` has the messages of that Linux.
- `lab.py setup NAME` installs Linux and QEMU from Hetzner's rescue system. It
  erases the first disk.
- `--disk nvme1n1` puts Linux on that disk instead of the first one, so anyOS can
  have the first.
- `lab.py firewall NAME` sets the provider's firewall: only the address of this
  computer comes in, IPv6 is shut. Do it before anyOS starts directly on the
  computer, and again when the address here has changed; the new rule replaces the
  old one. `--closed` shuts this computer out too, which proves that the firewall
  works.
- `lab.py restart NAME` is a hardware reset at the provider, it works while the
  computer hangs. `lab.py rescue NAME` does it into the rescue system, for a Linux
  that does not start any more.
- Cards of the development computer are never handed over.

## Graphics drivers

`tests/lab/graphics.py` makes four jobs for a graphics module. Each one is a
start of its own without a desktop, so a part that hangs does not hold up the
others. Nothing in them sets clocks, voltages or fans, and nothing writes firmware.

```sh
scripts/build_drm_module.py --driver i915
python3 tests/lab/linux_root.py build/lab-root        # Mesa from Debian 12, only for these tests
python3 tests/lab/graphics.py --root build/lab-root --device 0000:00:02.0 --output build/lab-i915
python3 scripts/lab/lab.py run build/lab-i915/start/job.json --on NAME --output build/lab/start
```

| Order | Job | What it answers | Passed means |
|---|---|---|---|
| 1 | `start` | Does the driver start the card, and does the copy engine (2D) work? | 4 MiB filled and copied, every word compared |
| 2 | `desktop` | Does the card bring the desktop to the screen correctly? More than 300 areas of all sizes, by the desktop's own way | `desktop copies: result 0`, every pixel of a 1920x1080 picture compared, also those that must not change |
| 3 | `buffers` | Can a program map memory, copy it and wait for the card? | `CLIENT PASS`, all contents compared |
| 4 | `programs` | Does 3D work? | Mesa names the card, and every pixel of a drawn picture is right |

For a particular Intel chip, pass `--i915-chip 9B41` (P15s Gen 1)
to `graphics.py` or to `direct.py` with `--programs`. Rebuild the Linux
root first. The GLES client queries the render node of its EGL display,
requires the lab node `/dev/dri/renderD128` and checks the DRM driver name
and chipset ID on that node. Require `GLES device: /dev/dri/renderD128 i915 8086:9B41`
before the Intel renderer and pixel results. The vendor is inferred from
i915. If EGL cannot report the node, the check fails. The ID identifies
the chip model, not an individual card or PCI slot.

Every job also says which connectors have a monitor. With one, `picture:` tells
how many pictures were shown in a second. Without a monitor the display part is
only started, not tested. `desktop` then copies to a picture that no screen shows.

The word PASS or FAIL comes only after `linuxkpi: devices released`. The driver
gives the card back five seconds after the last program closed it. A program is
ended after 90 seconds, a card that nobody uses is given back after a minute,
and a guest ends after seven minutes. If `start` fails, the other jobs are not
worth their time.

What is needed next when a job fails:

| Last line in `serial.log` | Next |
|---|---|
| nothing of `drmn` or `i915` | `lspci -nnk` and `dmesg` of the host: was the card really handed over? |
| `driver stopped` or a timeout in the start | the whole `serial.log`, and the same start with Linux in the guest |
| `copy engine: result` with an error or wrong words | `dmesg` of the host for refused memory accesses (DMAR) |
| `desktop copies:` with wrong pixels or `failed` | the line before it, and `dmesg` of the host |
| `CLIENT WRONG` | the line after it names the step |
| `GLES picture: … wrong` | the same Mesa in a Linux guest, to tell the driver from the card |

For an NVIDIA card (`--driver nouveau`) the firmware has to be named as well. It
is fetched for the test and only loaded into memory:

```sh
scripts/build_drm_module.py --driver nouveau --output build/nouveau
files=$(python3 tests/lab/nvidia_firmware.py --chip ad104 build/firmware | sed 's/^/--file /')
python3 tests/lab/graphics.py --driver nouveau --module build/nouveau/nouveau.mod $files \
    --root build/lab-root --device 0000:01:00.0 --output build/lab-nouveau
```

`--chip gp104` is the GTX 1080, which stays at the clocks it starts with. The Mesa
of Debian 12 is probably too old for the 3D test of an RTX 40, so only `start` and
`buffers` count there. A card that hangs may survive a reset of the computer,
then only switching off its power helps. No NVIDIA card has run this test yet:
rehearsed is only a computer without the card, where both jobs fail and end.

**A guest is not the computer itself.** QEMU gives the guest the card, but not
the memory that the firmware set aside for it: older versions show the address
of the host, version 10 shows none. The driver therefore leaves this memory alone
in a virtual machine (`drivers/gpu/intel/linux/stolen.c`).

- Holds for a notebook with the same generation too: start of the card, engines,
  memory of programs, 3D, interrupts, giving the card back.
- Does not: taking over the picture of the firmware, the built-in display and its
  brightness, the tables of the firmware (OpRegion, VBT), sleep, two graphics
  chips. Only a start on the notebook itself shows these.

### Direct start

What a guest cannot show, a start of anyOS on the computer itself can. Such a
computer has no keyboard and often no monitor, so it needs its own image:

```sh
scripts/build_drm_module.py --driver i915
ninja -C build stage1.bin stage2.bin image
python3 tests/lab/direct.py --output build/lab-direct
python3 tests/drivers/no_monitor.py --image build/lab-direct/anyos-bios.qcow2 --bios --output build/no-monitor
```

The only account is root, without a password. Set one in the image before the
computer is on a network. QEMU's BIOS cannot start from an NVMe disk, real ones
can: `--nvme` only works with the image for UEFI.

It starts with the driver, without asking. If no monitor is connected, the
desktop gets a picture of 1920x1080 in memory: the card copies there as it does
for a screen, and Remote Desktop shows it after someone has signed in. A monitor
that is connected later is used at once. With `--screen HDMI-A-1` the card sends
its picture to that connector although no monitor answered. That tests the
output, but nobody sees whether the picture is right.

These lines in `System/logs/system.log` tell how far it came:

| Line | Meaning |
|---|---|
| `copy engine: result 0` | the card works and moved 4 MiB correctly |
| `picture: NAME …` | connectors and what is connected there |
| `desktop copies: result 0, … 0 pixels wrong` | the desktop's way to the screen is right |
| `[OK] Desktop on …` | the desktop runs on this driver |
| `… the card has copied N areas, N MiB` | the card really does the work, not the processor |
| `[WARN] … the card stopped copying` | the processor has taken over |

With `--programs build/lab-root` the image also runs `buffers` and `programs` from
the table above, about a minute after the start. Their results are in
`System/var/lxe/rootfs/graphics-test.log` on the disk. `GLES picture: 0 of 4032 pixels
wrong, error 0` checks the green triangle and blue background. The 64 pixels
on the shared diagonal are excluded. Rebuild the lab root with
`tests/lab/linux_root.py` before using the updated check. Confirm the
expected hardware renderer and successful device release in the same run. The model draws nothing, so the
last line is `CLIENT FAIL 1` there: rehearse with `no_monitor.py --programs`, which
shows these lines. Mesa runs as a Linux program in this test. It shows that the
driver works, not that programs of anyOS have 3D.

**Never give such an image to others.** It skips the start menu, and the driver
starts without a way to choose the normal start.

Rehearse with the model of an HD Graphics 530 first (`--model SOCKET`, or
`--without` for a computer without the card). The model skips 3D commands, so
`programs` has to end with a wrong picture there.

### Working the desktop without a monitor

`tests/lab/look` works the desktop on the computer itself, where nobody can see
or type: it connects to the VNC server of the same computer, follows the steps
in `/System/lablook.txt`, saves pictures as `System/logs/look-NAME.bmp`, and
turns VNC off again. The passwords for VNC and for root are the two lines of
`/System/lablook.pw`. Start it with `svc start vncd` before it, for example from
the table of `crontab`. It runs once, until `System/logs/lablook.txt` is deleted.

VNC listens on every address of the computer, so shut everybody out first:
`lab.py firewall NAME --closed`. The provider's filter needs some seconds more
than it says; check the ports from outside before the start. Open it again to
fetch the pictures. The password prompt of the system takes no input over VNC or
Remote Desktop, on purpose, so nothing behind it can be tested this way.

These pictures show what anyOS draws, not what a monitor would show.

## USB, disks and network cards

`tests/lab/platform.py` makes a job for each kind of device. `tests/lab/platform.c`
runs in the guest instead of a desktop and writes lines with `LAB` to the serial log.

```sh
python3 tests/lab/platform.py --output build/lab-base --rehearse --url http://…     # here, with devices of QEMU
python3 tests/lab/platform.py --output build/lab-base --usb 0000:00:14.0 --expect-usb 046d:c31c --nvme 0000:02:00.0 --disk-model SAMSUNG
python3 scripts/lab/lab.py run build/lab-base/usb/job.json --on NAME --output build/lab/usb
```

| Job | What it does | Passed means |
|---|---|---|
| `usb` | three starts with the USB controller | it runs, and every device of `--expect-usb` is named |
| `nvme`, `sata` | 192 MiB at the start, in the middle and at the end, then a new start | every sector has its own right contents, both times |
| `lan` | link, five pings to the gateway, one file over HTTP | the file has the right checksum |

- **A disk is only written to if its model is right and its first MiB is empty.**
  Otherwise the test ends with `LAB REFUSED`, so a wrong address does not erase the
  Linux of the computer. Names such as `nvme0n1` can change with every start of Linux.
- `sata` needs the whole controller. It is left out if Linux starts from it.
- `lan` takes the address of the computer, uses no DHCP, and ends with a restart. The
  image then holds this address: it stays on the development computer.
- The guest gets the detailed serial log with `-fw_cfg name=opt/org.anyos/verbose,string=1`.
- The firmware of the computer has let go of a device before the guest gets it. Taking
  it over from the firmware is only tested by a start on the computer itself.

## Money

Usually a person orders the computer and then tells the lab about it:

```sh
python3 scripts/lab/lab.py adopt skylake --number 321 --days 3 --hour 0.1357
python3 scripts/lab/lab.py status
python3 scripts/lab/lab.py end skylake
```

The page of the agents (`scripts/vm-live`) shows the same in its tab "Lab", with
all runs and their pictures. The owner can end a computer there, but not order
one. `lab.py state` gives out what it shows. Runs are kept in
`~/.local/state/anyos-lab/runs`, a `title` in `job.json` names them.
`~/.local/state/anyos-lab/guide.md` appears there as "What you have to do".

- A computer is ended exactly D days after it was ready, by `end` or the timer. The
  provider only knows whole days, so the day that is fixed there is a net for the
  case that this computer is off, and the limit counts up to that midnight.
- `python3 scripts/lab/access.py` asks the person who pays for the access data and
  the limit, with `--link` on a page that works once in the own Tailscale network. It makes the SSH key and starts a timer of the user.
- `adopt` tries to fix the last day at the provider. Hetzner's web service knows a
  day, but its help says that dedicated computers can only be cancelled at once.
  Not tried yet. If the day is not taken, `adopt` warns, and the timer ends the
  computer with `lab.py due`. That needs the development computer to run.
  Otherwise the person has to cancel at <https://robot.hetzner.com>. The price of
  a month is the most that Hetzner charges for each month.
- `lab.py order` lets Hetzner check an order without sending it. With `--buy` it
  orders, one computer at a time, only with the processor that was named, without
  a price for the setup and within the limit. Only after the person who pays has
  said yes to this very computer. Hetzner needs "Ordering" allowed in the settings
  of the web service. The check and a real order worked on 2026-12-28.
- The timer uses a copy of the tool in `~/.local/share/anyos-lab`, so it works
  while this folder is changed or gone. After a change of the tool run
  `access.py --timer`. If the timer fails, stands still or this computer was off
  for a day while one was rented, `status` and the tab "Lab" warn.
- A computer over the limit is in the book, but no test runs on it.
- `~/.config/anyos-lab/limit.json`, such as `{"month": 25, "vat": 19}`, is the
  limit of a month. The latest possible end counts, not the planned one. Without
  this file the limit is zero.
- `run … --end` ends the computer after the tests, also if they fail.
- The access data of the web service are in `~/.config/anyos-lab/hetzner.json`
  as `{"user": "…", "password": "…"}`, readable only by the user. They can order
  computers as well, so they never leave the development computer.

The tool computes the cost itself. The bill of the provider counts.

## Rules on rented computers

- Only images whose commit is on `origin/main`. `manifest.json` next to the image
  has to name it. No keys and no private data.
- Never write firmware, VBIOS, clocks, voltages or fan limits.
- Results go to `driver-compatibility.json` with the words "rented hardware".

## Checks

```sh
python3 tests/lab/rented.py                                      # model of the web service
python3 tests/lab/local.py --build build --output build/lab-local   # guests on this computer
python3 tests/lab/local.py --build build --output build/lab-off --off
python3 tests/lab/local.py --build build --output build/lab-far --far
```

## Results

Every run on a real device goes into [hardware-tests.json](hardware-tests.json),
also a failure. Then `python3 tests/compat/hardware_tests.py --write` makes
[the page](hardware-tests.md), and `tested` in
[driver-compatibility.json](driver-compatibility.json) becomes `hardware`. The
website reads both files. The order of the graphics cards is Intel, AMD, NVIDIA,
each with 2D and 3D.
