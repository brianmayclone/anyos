# Waiting and locks in WXE

A thread that waits sleeps until somebody wakes it. Nothing asks the object
again and again.

## Objects of the kernel

`kernel/src/syscall/windows/waits.rs` holds the waits for events, mutexes,
semaphores, threads and processes, alone or for up to 64 of them at once.

1. The waiting thread writes down the places that it waits for (`Sleeper`).
2. It looks at the objects. If one is signaled it takes it and goes on.
3. It looks once more under the lock of the scheduler and falls asleep under
   the same lock (`scheduler::block_unless`).

Whoever changes an object changes it first and then calls `wake` or `wake_one`.
So either the look in step 3 finds the change or the wake finds the sleeper.

- `wake_one` is for objects that only one thread can take: mutexes and events
  that reset themselves. Waits for all objects are always woken, and a thread
  that goes on for another reason passes the wake to the next.
- The end of a thread or a program wakes everybody who waits in this way. It is
  rare, and the scheduler knows it at once.
- After 100 ms a sleeper looks again. This is a safety net. Named pipes do not
  call `wake` yet, a wait that includes one looks every millisecond.

## Locks of the programs

Critical sections and SRW locks are words in the memory of the program. Without
contention they need no call to the kernel. A thread tries for a moment and then
sleeps at the word:

| Service | Arguments | |
|---|---|---|
| `0x0330` | count, handles, milliseconds | wait for any of these objects |
| `0x0331` | address, expected value, milliseconds | sleep while the word has this value |
| `0x0332` | address, most | wake this many threads that sleep at the word |

- **Critical section:** `LockSemaphore` is the lock: 0 free, 1 taken, 2 taken
  while others may sleep.
- **SRW lock:** bits 0 to 30 count the readers, all of them set mean exclusive
  access. Bit 31 says that threads sleep.

`msvcrt.asm` has the code for PE32+, `win32/runtime.c` and `win32/sync.c` the
same for PE32.

## Tests

- `tests/compat/windows_locks.c`: six threads at every kind of lock in both
  widths, order, limits and waits that took too long. It is part of `run.py`.
- `tests/compat/windows_speed.c`: how long single calls take. Turn the detailed
  kernel log off for it, the log takes longer than most calls.
- `windows_waits_are_woken` in the kernel tests.
