# CPU scheduling and power management

## Context and power policy

- x86-64 context switching validates context canary, checksum, stack pointer,
  and return address before loading a saved context.
- AArch64 context switching now follows the same save/restore contract: context
  fields are written first, then canary and checksum, then `save_complete` is
  published after a store barrier. Restore validates `save_complete`, canary,
  checksum, stack pointer, and kernel return address before branching.
- The scheduler skips ready threads while `save_complete == 0`; this prevents a
  second CPU from restoring a context that is still being saved by another CPU.
- CPU power management now has a common HAL-facing policy layer plus separate
  x86 platform backends:
  - `kernel/src/arch/x86/power/intel.rs`
  - `kernel/src/arch/x86/power/amd.rs`
  - `kernel/src/arch/x86/power/kvm.rs`
- The HAL exposes CPU power profile query/set/sync functions.
- `sys_sysinfo(cmd=5)` exposes CPU power status and profile control to
  privileged userspace.
- `anyos_std::sys` exposes `cpu_power_info()` and `set_cpu_power_profile()`.
- The Settings app has a Power page with persisted profile, placement policy,
  and efficiency-bias settings.
- `init` registers the power-profile confd schema and applies the stored profile
  during boot after confd is ready.

## Measuring idle waits on x86-64

Capture the serial log and select lines containing `idle cpu=`. Existing
scheduler maintenance logs cumulative counters for each CPU once a minute.
The same lines are available through `anyos_std::sys::dmesg` with a 32 KiB
buffer. Read only the number of bytes returned by the call.
Save the first sample after 60 seconds and another 300 seconds later.
The log is a ring buffer, so save both samples as they arrive. Use the same
CPU and boot. Divide the increase in `wakes` by the difference in log
timestamps in seconds (the prefix is in milliseconds). Repeat for each
source. A missing source has count zero.

- `irqN` counts the first interrupt observed during each wait. IRQ 0 is
  the PIT, 16 the local timer, 20 a TLB shootdown and 22 a reschedule.
  A short local deadline still counts as IRQ 16. Shared lines identify
  the interrupt, not which device or thread requested work.
- `noirq` counts returns without an observed interrupt.
  When MWAIT returns without an interrupt, an IRQ arriving before the
  idle loop observes that return can still be counted as the first IRQ.
- `hlt_us` and `mwait_cN_us` measure elapsed TSC time for completed waits
  by requested state, including entry and exit overhead. A wait crossing a
  sample boundary contributes to the later sample. Counters are sampled
  independently. Without TSC calibration the log says `time=unavailable`.

A VM includes time when the host deschedules a virtual CPU. Actual C-state
residency and power consumption require measurements on hardware.

## Placement and CPU affinity

Native applications use `anyos_std::process::cpu_affinity()` and
`set_cpu_affinity(mask)`. Replacing a process mask resets the thread masks
in its address space. A thread may narrow its mask within the process set.
A kernel continuation stays on its owner until a safe user return. A remote
change can take until the next such boundary to become effective.

LXE resolves Linux task IDs and inherits the calling thread mask on fork.
WXE implements the current process and current thread pseudo-handles in
both PE widths. Other process handles, Windows processor groups beyond
one mask and CPU hot removal remain outside this implementation.

A short display-capable task can move forward within its priority level.
Its CPU queue earns one such turn per four dispatches, or per three when
four or more peers are waiting. In a long queue a wake can reserve a turn
behind one or two peers while the budget recovers. More than one CPU tick
in the previous burst, batch policy or a timer wake within one tick of the
last timer wake disables this preference. Event wakes remain eligible.
This estimates interactive activity without knowing the foreground window.
A sustained render loop may receive no boost.

An idle CPU records a queue as local-only after a full steal attempt finds
only saved continuations pinned to their owner. A new enqueue clears the
hint. Incomplete saves, CPU masks and bandwidth limits never establish it,
since their eligibility can change while a task remains queued.

On movable wakes, load takes precedence over core class. On a tie, short
interactive work prefers performance cores and batch work prefers efficient
cores. The x86 policy requires both classes to be reported by CPUID.
The class mappings follow the [x86 topology definitions](https://github.com/torvalds/linux/blob/master/arch/x86/kernel/cpu/topology_common.c).
Symmetric and unrecognized systems retain locality and load balancing.
The Power page placement settings still need integration.

### Regression checks

Run the host queue suite in `tests/run_queue.rs`. Compare its ignored
benchmark on the same host CPU with the same compiler options. It measures
queue operations only. Compile `tests/compat/affinity.c` with
`gcc -static -O2` and run in LXE on a private overlay. Check exit status
zero for each CPU count. The test verifies both the returned mask and
actual CPU after yields and forks. Also run `tests/compat/sched.c` for
parallel progress. Use the PE32 and PE32+ compatibility suites for WXE.

For wake latency, build `tests/compat/sched_latency.c` with
`gcc -O2 -static` and run the binary in LXE. It binds a periodic task and
eight workers to the last allowed CPU. Each two-second window reports
lateness in guest milliseconds beyond a requested 4 ms sleep. A miss means
at least 4 ms of extra delay. Zero means no extra tick was observed.
The next interval starts when the task runs, so check both sample count
and misses. Compare completed blocks of 65,536 integer operations to guard
against throughput regressions. Repeat on fresh guests with matching vCPU
placement. Record host load and outliers along with the median.

### Hardware rollout

- [Scheduler and affinity #1287](https://github.com/brianmayclone/anyos/issues/1287)
  covers heterogeneous machines and frame latency under contention.
- [Memory and CPU features #1292](https://github.com/brianmayclone/anyos/issues/1292)
  covers portable instruction dispatch, page faults and allocation.
- [I/O #1067](https://github.com/brianmayclone/anyos/issues/1067)
  covers small reads and shared metadata.
- [Microcode #1291](https://github.com/brianmayclone/anyos/issues/1291)
  tracks early loading. The read-only `tools/microcode_inventory.py`
  accepts local Intel and AMD files and emits unsigned JSON for inspection.
  It performs structural checks and Intel additive checksum validation.
  File hashes identify inputs only. Boot integration requires authenticated
  vendor payloads, per-CPU platform matching, revision checks and a tested
  recovery path. No firmware is bundled or applied by the inventory tool.
  See [early loading](https://docs.kernel.org/arch/x86/microcode.html) and
  [Spectre mitigations](https://docs.kernel.org/admin-guide/hw-vuln/spectre.html).

## Absolute Context-Switch Stability Contract

Context switches must never jump to a stale, partially saved, user-controlled,
or corrupted return address. The invariant is:

1. A runnable thread may only be restored when `save_complete == 1`.
2. The assembly save path must write all CPU context fields before publishing
   `save_complete`.
3. The final save path must write:
   - all register fields,
   - stack pointer,
   - return/program counter,
   - address-space pointer,
   - canary,
   - checksum,
   - then `save_complete`.
4. The restore path must validate before loading state:
   - `save_complete == 1`,
   - canary matches `CANARY_MAGIC`,
   - checksum matches the saved fields,
   - stack pointer is in a valid kernel stack range,
   - return/program counter is in valid kernel text/trampoline range.
5. Context restore must halt the current CPU or enter a non-returning diagnostic
   path on validation failure. It must never "try anyway".
6. Scheduler code must clear `save_complete` before releasing a context to the
   low-level switch path and may only requeue a thread as eligible after the save
   side marks it complete.

## Memory-Management Hot Paths

Stability expectations:

- Kernel stacks must have guard pages wherever the architecture mapping layer can
  enforce them.
- Page-table switches must be synchronized with scheduler state so a thread never
  resumes with another process' address space.
- TLB/PCID handling must preserve correctness before performance. Avoiding TLB
  flushes is only allowed when CR3/PCID identity is known.
- Heap and frame allocators must never reuse memory that still belongs to a
  runnable or save-in-progress thread.
- Deferred thread reaping must keep stacks and contexts alive until no CPU can be
  executing, saving, or restoring them.

## CPU Power HAL

The common power policy lives in `kernel/src/arch/x86/power.rs`; vendor and
virtualization behavior is split into platform files.

Driver IDs:

- `0`: none
- `1`: Intel HWP
- `2`: Intel legacy PERF_CTL
- `3`: AMD P-state
- `4`: KVM/host fallback

Profiles:

- `0`: Power saver
- `1`: Balanced
- `2`: Performance

Behavior:

- On battery, `Balanced` leans further towards energy on processors that choose
  their clock themselves. The highest clock stays available for longer work.
  After a second of rest it also gives up the turbo until there is work again.
- On mains, `Balanced` keeps the turbo at rest too, so that short work after a
  pause is not slowed down.
- A computer without a battery whose firmware calls it a desktop, workstation
  or server counts as running on mains, once the firmware was searched for
  batteries. Until then, the source is unknown.
- Intel HWP writes `MSR_HWP_REQUEST` with min/max ratio and EPP-style profile
  hints.
- Intel processors without HWP, or with HWP switched off by the firmware, use
  SpeedStep. `MSR_PERF_CTL` only gets the lowest ratio, the base ratio or the
  highest turbo ratio that the processor states, read on each
  core. If a core does not state its own, it gets that of the first one. This applies to the listed
  Core and Xeon models from Sandy Bridge to Raptor Lake. Nothing is written if
  SpeedStep is off, a value is implausible or the model is not listed. Atoms
  are left alone, because on some the register also sets the voltage.
- While the firmware allows fewer speeds (`_PPC`), for example with a weak power
  adapter, SpeedStep stays at or below that ratio, also when the administrator
  sets one. anyOS reads the limit at the start, when the firmware reports a
  change and after sleep, and uses the lowest one that any processor states. A limit
  that cannot be read, or whose entry in `_PSS` holds more than a ratio, leaves
  the last one in place, and at the start the list is then not used. Processors with HWP or CPPC and AMD states limit themselves.
- The first Core i generation keeps the multiplier in other bits. For its models
  with two cores (Arrandale, Clarkdale) anyOS takes the values from the
  firmware's list (`_PSS`), and only if every processor states the same list,
  it holds nothing but multipliers and its base clock fits `MSR_PLATFORM_INFO`. Otherwise the clock stays as the
  firmware left it. anyOS does not announce itself with `_PDC`, so firmware that
  loads the list only afterwards has none. Models with four cores or more
  (Nehalem, Gulftown) are not controlled.
- AMD processors with CPPC (CPUID 8000_0008h EBX bit 27) get a minimum, a
  maximum and a speed/energy preference and select their clock themselves.
- Other AMD processors get a state in `MSR_AMD_PSTATE_CTRL`, from state 0 to
  the slowest one that the processor states (`C001_0061h`). The fastest one
  permits the boost. Lower ones are used from family 17h with at least three
  states, of two only the slower one for rest. Older families stay at the
  fastest state in every profile.
- These two do not raise the clock under load. The CPU monitor does it every
  100 ms. Balanced uses the lowest clock only on battery and after a second
  without work, the highest clock without turbo for normal work on battery and
  the turbo for lasting work. On mains power it keeps the highest clock, and
  the one without turbo from 90 °C until 80 °C.
- KVM/hypervisor mode records the host-facing CPU surface and reports frequency
  using TSC/APERF data, but does not perform unsafe host P-state writes unless a
  safe synthetic backend is added later.

## confd Schema

Namespace: `profile/power`

System-scope keys:

- `config/profile`: active energy profile, default `1`.
- `scheduler/placement`: task placement policy, default `1`.
- `scheduler/efficiency_bias`: scheduler efficiency bias percent, default `50`.

Boot behavior:

1. `init` waits for confd readiness.
2. `init` registers the `profile/power` schema.
3. `init` loads the stored `config/profile`.
4. `init` applies the profile through `anyos_std::sys::set_cpu_power_profile()`.

Settings behavior:

- The Settings Power page reads and writes these keys through confd.
- Profile changes are applied immediately through the kernel sysinfo control path.
- Scheduler placement and efficiency bias are currently persisted and ready for
  the next scheduler integration stage.
