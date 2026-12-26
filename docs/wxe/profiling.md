# Where a Windows program spends its time

Start the system with the entry **Verbose** of the boot menu. The kernel then
measures all Windows programs and writes a report to the serial log every ten
seconds, and once more when a program ends that computed for a second or more.
Writing the other messages of this entry costs time as well. The system call
`SYS_SET_SERIAL_VERBOSE` (283) switches them off for a test. Measuring goes on
meanwhile, and the next report after switching them on covers the whole time.
Without the entry Verbose nothing is measured.

| Line | Meaning |
|---|---|
| `wxe time:` | Services with the largest sums since the start of the system, as `number=time/calls`. The time runs from entry to return and contains waiting. |
| `wxe samples:` | The three programs that computed most. The timer looks once per millisecond on each processor. The samples are added up per module. `kernel` stands for system calls, page faults and interrupts, `generated code` for memory outside all modules, such as the output of a just-in-time compiler. |
| `wxe kernel samples:` | Places inside the kernel for the first of these programs. |
| `wxe exception:` | A processor exception that the kernel hands to the program: code, module, distance from its start, kind of access (0 read, 1 write, 8 execute) and address. Programs handle many of them themselves. |
| `wxe frees:` | Calls of `NtFreeVirtualMemory` of this program by calling module, kind and size. The module is a guess from the stack. |

`tests/compat/kernel_samples.py LOG KERNEL.elf` turns the places into function
names. The file must belong to the kernel that wrote the log.

The timer cannot interrupt code that has interrupts switched off. Such a section
counts at its end. In a virtual machine this also contains time that the host
gave to other programs, so compare runs with a similar load. On Linux
`/proc/PID/task/TID/schedstat` of the processor threads shows this time.

The sources are `durations.rs`, `samples.rs` and `frees.rs` in
`kernel/src/syscall/windows`.
