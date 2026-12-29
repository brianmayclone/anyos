# Large shared sections under memory pressure (#2542)

On 28 December 2026 a 4 GiB x86-64 VM with standard VGA ran the kernel
from `49da6d6868`. The test image was anyOS 0.6.7943 (`8631fdf995`).
The only additional change was a licence entry for a CI fixture.

## Guest behaviour

A Win64 probe created a 1,536 MiB anonymous committed section with two
views. It checked the initial zero and wrote a nonzero byte on every 4 KiB
page, checking the byte through the second view. Each control unmapped both
views, closed the handle and exited with code 0.

For pressure, the probe first touched private memory in 32 MiB steps
until at most 768 MiB remained free. On 0.6.7941 (`f70c638795`), AMID
exited and the probe did not finish within 240 seconds. With the new kernel,
after 2,784 MiB of private allocations, the program reached the 640 MiB
progress mark in the section. A page fault with 63 MiB free ended the
program with SIGSEGV (139). AMID stayed up. The terminal accepted commands
and the next control could use the whole section again.

The kernel checks available memory before and after allocating a new
shared frame. Existing frames remain accessible. The check cannot reserve
memory atomically against every other allocator. The probe did not recover
from the failing access inside the Windows program.

## System-wide free memory

Two controls left 3,648,284 and 3,647,756 KiB free. Each row then pairs a
pressure run with a successful control. Changes compare consecutive pairs.
A separate VM ran only controls at the same nine target times, with at most
528 ms difference relative to the first reading.

| Pair | Free after pressure (KiB) | Free after control (KiB) | Change (KiB) | Change with controls only (KiB) |
|---|---:|---:|---:|---:|
| 1 | 3,650,152 | 3,639,380 | −8,376 | −536 |
| 2 | 3,650,128 | 3,639,356 | −24 | −540 |
| 3 | 3,650,104 | 3,639,332 | −24 | −24 |

The strict check for a return to the initial free-memory reading failed.
The decrease was 8,424 KiB against 1,100 KiB for controls alone. The extra
7,324 KiB remains unexplained. The large first decrease did not recur in
the next two pairs. These totals include all processes and caches.

For #2549 the same Win64 executable ran on 0.6.7900 (`22acbee0c433`) and
0.6.7943. Each pair used an ordinary invalid write followed by a control
that processed twelve 128 MiB sections in sequence to fit the older limit.
The last pair lost 24 KiB on both builds, 12 KiB per step. The corresponding
idle pair with only two calls to `free` lost 8 KiB. These comparisons do
not identify the owner of the memory.

## Section accounting after process exit

In a separate run, the QEMU monitor read the kernel's `shm::LARGE_PAGES`
counter at the address from the matching ELF symbol table. In all five
controls and all three pressure runs it read zero before launch, 393,216
pages with both views mapped, zero when the launcher exited and zero again
three seconds later. The full 1,536 MiB charge was released in every case.
This counter records capacity charged to large objects. It cannot show
whether every individual physical frame was returned.

System-wide free memory in this run decreased by 4,800, 7,204 and 24 KiB
across the three pairs. During the second pair the kernel heap grew from
40,960 to 45,056 KiB. The timing and size of the larger changes varied
between runs. No exact cause has been established.

## Longer run on the same image

Two initial controls, six pressure and control pairs and four more
controls ran in a fresh VM. All six pressure processes exited with 139,
all twelve controls with 0. AMID stayed up. The first attempt to collect
this longer series stopped after four pairs when kernel output split a
serial marker. The table uses only the complete repeat.

All memory values are in KiB. Heap columns show total and used space
after the control. The last column shows `LARGE_PAGES` after mapping,
at launcher exit and three seconds later. Each pressure run had the same
counter readings as its paired control. The counter started at zero
before every launch. All swap slots were free at every measurement.

| Step | Free after pressure | Free after control | Heap total | Heap used | Charged pages |
|---|---:|---:|---:|---:|---:|
| Initial 1 | — | 3,647,888 | 40,960 | 31,388 | 393,216 / 0 / 0 |
| Initial 2 | — | 3,647,716 | 40,960 | 31,391 | 393,216 / 0 / 0 |
| Pair 1 | 3,651,140 | 3,647,536 | 40,960 | 31,372 | 393,216 / 0 / 0 |
| Pair 2 | 3,651,116 | 3,635,716 | 45,056 | 31,372 | 393,216 / 0 / 0 |
| Pair 3 | 3,645,948 | 3,635,176 | 45,056 | 31,372 | 393,216 / 0 / 0 |
| Pair 4 | 3,645,924 | 3,645,904 | 45,056 | 31,372 | 393,216 / 0 / 0 |
| Pair 5 | 3,645,900 | 3,635,128 | 45,056 | 31,372 | 393,216 / 0 / 0 |
| Pair 6 | 3,645,876 | 3,635,104 | 45,056 | 31,372 | 393,216 / 0 / 0 |
| Extra 1 | — | 3,634,580 | 45,056 | 31,372 | 393,216 / 0 / 0 |
| Extra 2 | — | 3,634,568 | 45,056 | 31,372 | 393,216 / 0 / 0 |
| Extra 3 | — | 3,634,560 | 45,056 | 31,372 | 393,216 / 0 / 0 |
| Extra 4 | — | 3,634,560 | 45,056 | 31,372 | 393,216 / 0 / 0 |

The heap grew by 4,096 KiB in pair 2. Its size and used space at each
subsequent control stayed constant. Physical memory free after control
4 rose by 10,728 KiB, then fell by 10,776 KiB at control 5. The final
four changes were −524, −12, −8 and 0 KiB. The last reading was 13,156 KiB
below the second initial control. The higher and lower readings recurred
despite the section charge returning to zero each time.

## Separate checks

- A native swap test read back the pattern after paging and restored all
  262,140 KiB of available swap. The section pressure tests alone did not
  demonstrate paging.
- KUnit passed 3,902 unit and 670 integration assertions, including shared
  section lifetime and commit failure across a 512-page boundary.
- A complete run passed 28 WXE checks across PE32 and PE32+, including
  both large section probes. An earlier run stopped after nine checks
  when the shell received a truncated command. No physical GPU or Steam
  session was used.
