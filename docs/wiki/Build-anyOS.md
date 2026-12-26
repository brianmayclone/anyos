# Build anyOS

You need a computer with 64-bit Linux, 30 GB of free space and 12 GB of memory. Ubuntu
24.04 and 26.04, Fedora 45 and Arch Linux were tested. The first complete build takes
about an hour on eight processor cores.

```sh
git clone https://github.com/brianmayclone/anyos.git
cd anyos
bash scripts/setup_toolchain.sh --install
bash scripts/build.sh
bash scripts/run.sh --kvm --std --snapshot
```

1. The first script names missing tools and asks before it installs them. It ends with
   `Ready`.
2. The build ends with `Build complete`. The system is in `build/anyos-uefi.img`.
3. The last command starts it in QEMU. With `--snapshot`, changes are lost on exit.

## Which build do I need?

| Command | Result |
| --- | --- |
| `scripts/build.sh --basic` | Much faster. Enough for the kernel and native programs. |
| `scripts/build.sh` | The complete system |
| `scripts/build.sh --iso` | The same, with an installer |
| `scripts/build.sh --jobs 2` | Uses less memory |

After a change, run the same command again. Only changed parts are built. Restart QEMU to
see them.

**Updating an old checkout, error messages, cleaning up:** see the full guide
[Build anyOS step by step](../building.md).

Next: [Project layout](Project-layout.md)
