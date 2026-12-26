# 3D in a machine

[Control center](../avm-control-center.md) · [Tested systems](guests.md)

Programs in a Linux guest can draw with Vulkan. Switch on *3D acceleration for
Linux* in the settings of the machine, section *Graphics*, while it is off. In a
configuration file these are the keys `graphics=virtio` and `acceleration=yes`.
The switch is off by default.

The guest needs the Venus driver of Mesa. Fedora 45 has it installed.
`vulkaninfo --summary` then lists a device called *Virtio-GPU Venus*.

AVM uses the [graphics interface](../graphics-api.md) of anyOS and no driver of a
card. Only the graphics service, which draws with the processor, supports virtual
machines so far. A graphics card in the computer is not used.

If 3D is not available, the machine starts without it and AVM says so in its text
output. This is so on computers with an Intel processor, because AVM cannot take
memory back from a running guest there.

## Limits

- Vulkan only. OpenGL in the guest works as before, drawn inside the guest.
- Windows has no driver for it.
- The memory for drawing may take 2 GiB per machine, one piece 256 MiB, and one
  without a Vulkan object 64 MiB. Mesa asks for 8 MiB of that kind at the start.
- 32 programs can use Vulkan at the same time.

## Tested

On 26 December 2026 with Fedora 45, Mesa 26.2.3, four processors and 4 GB:

- `vulkaninfo`, `vkcube` and two `vkcube` at once,
- a restart and *Turn off* while both were drawing, and a new start after it,
- a program that takes memory until AVM refuses. It gets an error after 2 GiB, and
  `vkcube` runs after it.

`vkcube --c 1000 --present_mode 1` draws 1000 pictures as fast as it can. It took
3.6 to 4.6 seconds in five runs after each other. In turns with the renderer
inside the guest, on a computer that was busier, two runs took 5.8 and 11.2
seconds, and the guest's own renderer needed 9.7, 13.5 and 13.9 seconds. anyOS
itself ran in a virtual machine.

Not tested: games, other Linux systems, real computers.

## Structure

| Part | Work |
| --- | --- |
| `bin/avm/src/vm/virtio/gpu/acceleration.rs` | Reads and checks the requests of the guest |
| `bin/avm/src/vm/virtio/gpu/renderer.rs` | Keeps contexts and memory, turns requests into jobs |
| `bin/avm/src/vm/graphics.rs` | One thread that does the jobs with the graphics interface |

Processors of the guest never wait for a job. The commands themselves go to the
graphics service, which checks them. A context with wrong commands is lost, and
the machine keeps running.
