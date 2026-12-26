# Build anyOS

You need a computer with 64-bit Linux. Ubuntu 24.04 and 26.04, Fedora 45 and Arch Linux
were tested.

## The quick way

This is enough for the kernel and for programs of your own. The first build takes a few
minutes.

```sh
git clone https://github.com/brianmayclone/anyos.git
cd anyos
bash scripts/setup_toolchain.sh --install --basic
bash scripts/build.sh --basic
bash scripts/run.sh --kvm --std --snapshot
```

## The complete system

This adds the parts for programs from other systems, among others. It needs 30 GB of free
space and 12 GB of memory. The first build takes about a quarter of an hour on eight processor cores.
In the folder `anyos`:

```sh
bash scripts/setup_toolchain.sh --install
bash scripts/build.sh
bash scripts/run.sh --kvm --std --snapshot
```

In both cases:

1. The first script names missing tools and asks before it installs them. It ends with
   `Ready`.
2. The build ends with `Build complete`. The system is in `build/anyos-uefi.img`.
3. The last command starts it in QEMU. With `--snapshot`, changes are lost on exit.

## Which build do I need?

| Command | Result |
| --- | --- |
| `scripts/build.sh --basic` | The quick way, without the large parts |
| `scripts/build.sh` | The complete system |
| `scripts/build.sh --iso` | The same, with an installer |
| `scripts/build.sh --jobs 2` | Uses less memory |

After a change, run the same command again. Only changed parts are built,
which takes seconds. The list of packed programs is long every time. Restart QEMU to see
the change.

**Updating an old checkout, error messages, cleaning up:** see the full guide
[Build anyOS step by step](../building.md).

Next: [Project layout](Project-layout.md)
