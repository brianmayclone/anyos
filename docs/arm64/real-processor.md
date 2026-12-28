# On a real ARM64 processor

State of December 28, 2026. QEMU for Windows with its hypervisor (WHPX), `-cpu host`, Cortex-X925 cores.
A real processor shows what emulation hides: the order of memory accesses, forgotten cache care and stale translations.

## Running the tests there

`scripts/arm64/whpx/qemu-system-aarch64` stands in for the QEMU of Linux in WSL. The tests stay the same:

    export PATH=$PWD/scripts/arm64/whpx:$PATH ANYOS_QEMU=/mnt/.../qemu-system-aarch64.exe ANYOS_QEMU_TMP=/mnt/.../tmp
    python3 -B tests/compat/wxe-arm64/image.py --log serial.txt

The emulated run stays part of every check. It uses another processor (Cortex-A72) without PAN and with a physical timer.

## What it needed

| Difference | Answer in the kernel |
|---|---|
| A hypervisor may leave out the physical timer. | The virtual timer and its counter everywhere, on every processor and for programs. |
| Device registers trap to the host, which only understands plain loads and stores. | `arch::hal::device`, one instruction without writeback per access. |
| Processors with PAN refuse kernel access to pages of programs. | Switched off per processor at its start, see below. |
| The queue of a VirtIO device can be shorter than ours. | `queue_size` takes what the device offers. |
| A program got a zero as its second thread pointer. | The loader hands over the value of the thread. |

## Open

- **Security: PAN is off.** Page tables, copies from and to programs and the layers read memory of programs directly.
  x86-64 has the same protection under the name SMAP. Turning PAN on needs one marked way for all these accesses, for both processors together.
- **Graphics drivers of the Android layer:** `vulkan.lavapipe.so` computes and draws, see `tests/compat/axe-arm64/vulkan.py`.
  `vulkan.venus.so` is built, not tested in a guest.
  Before `main` takes them over: the prebuilt parts `lavapipe-`, `native-vulkan-` and `llvm-` change their names, since the processor becomes part of them,
  and PyYAML 6.0.3 has not been used for the build on x86-64.
- Power cuts, long runs and code that Java makes while it runs have not been tried here yet.
