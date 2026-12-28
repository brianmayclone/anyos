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
- After 100 ms a sleeper looks again. This is a safety net.

## Named pipes and completion ports

Both ends of a pipe wait at its server, for data, for room or for the other end
to go away. `End::changed` wakes them after every change.

Overlapped requests wait in the program: one thread per process finishes them
all (`win32/completion.c`). It asks service `0x030d` with function 19 for the
news of its process. The kernel raises that number whenever something happens to
a pipe on which this process has tried a request, so nothing is lost between a
look at the requests and the sleep. The thread stays for two seconds after the
last request, because the next one usually follows soon.

## Messages, input and answers

A thread with windows waits for several things that are no objects: messages
from other threads and programs, answers to its own, input from the window host.
Everybody who has something for a thread calls `waits::tell_thread` or service
`0x0334` afterwards. That raises the number of news of this thread.

1. The thread asks for its number (`0x0334` with 0).
2. It looks at everything that may have arrived.
3. It waits with `0x0333` and that number, for objects as well if it likes.

| Service | Arguments | |
|---|---|---|
| `0x0333` | number, count, handles, milliseconds | wait for any of these objects or for news, reported like one more object |
| `0x0334` | thread, or 0 | tell a thread of the same user, or ask for the own number |

`win32/news.h` has this for the messages of both widths. Everything that is sent
or answered tells the other thread, and so do a timer that another thread sets
and a repaint that it asks for. A message loop sleeps until the next timer of
its thread, at most 10 ms, because a new color scheme, a USB device or a pointer
that has left the window do not tell. With handles that are no objects of the
kernel, such as timers and consoles, it still looks once a millisecond. A call
that another thread queues for an alertable wait (`QueueUserAPC`) tells as well.

COM calls use the same number (`context_call.h`, `remote.h`,
`win32/sta_proxy.h`). The apartment of an object is the number of its thread, so
a caller stores its call and tells this thread, and the thread tells the caller
when it is done. Between programs the kernel does both: `rpc.rs` tells the
threads that found no call and the one that waits for an answer,
`activation.rs` the thread at the other end of a ticket. Whoever waits for an
answer looks again after 100 ms in any case, a thread that waits for calls
after a second.

The receivers of a local RPC server and its callers (`win32/rpc.c`) work the
same way. `tests/compat/windows_rpc_wake.c` measures how soon they notice a
call, the end of a server in the middle of a call and the end of the listener.

## Changes in the registry

Each program reads and writes the files of the registry itself. After a change
it tells the kernel with service `0x0335`, and the kernel signals the events of
all programs that watch this key (`registry_watch.rs`, `registry_notify.h`).

| Operation | Arguments | |
|---|---|---|
| 1 | key, event, path, filter, subtree | watch for one change |
| 2 | path, kind of change | a key or value was made, changed or removed |
| 3 | key | the key is closed, its watches end with a signal |

The end of the thread that asked ends a watch too, unless the program wants it
to go on. Only changes of names (1) and of values (4) are noticed. A filter with
nothing but attributes or security is refused.

A window belongs to a native program, the window host (`bin/wxeui`). Both share
the memory of the window. The kernel tells the host after each command and
picture, the host tells the owner after each answer and event. For this it has
the native call `window_news`, which reaches the owner of its own window and
nobody else (`ui/host_news.rs`). Events from the desktop, such as keys and
clicks, count as news too (`event_bus::channel_tells`). Without work the host
still looks every 10 ms, for its timers.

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

## Waitable timers

`win32/timer.c` keeps the timers of a program in its own memory. A thread that
waits for one sleeps at a word until the timer is due or its own limit is over.
A new time and the end of a timer change this word and wake the thread. A wait
for a time of day looks again after a second, because somebody can set the clock.
A wait for several objects with a timer among them still looks once a
millisecond.

## Tests

- `tests/compat/windows_locks.c`: six threads at every kind of lock in both
  widths, order, limits and waits that took too long. It is part of `run.py`.
- `tests/compat/windows_pipe_wait.c`: pipes with and without overlapped
  requests, events and completion ports. It is part of `run.py` as well.
- `tests/compat/windows_timer_wait.c`: timers that are due, repeat, start late
  or end while a thread waits. It is part of `run.py`.
- `tests/compat/windows_speed.c`: how long single calls take. Turn the detailed
  kernel log off for it, the log takes longer than most calls.
- `tests/compat/windows_loop_wakes.c` measures a 20 ms timer, repaints of a
  window and its child, a posted message and an event. The sender reads the
  requested action once per round. Previously, a fast receiver could advance
  to the event test before the sender returned from posting the last message,
  leaving an extra event for the timeout check.
  On 28 December 2026, freshly built `loopwakes32.exe` and `loopwakes64.exe`
  each passed five runs in a 4 GiB x86-64 VM on anyOS 0.6.7943
  (`8631fdf9954d`). Each run reported all five measurements over 25 rounds
  each, checked both timeouts and exited with 0. This checks the test program
  itself ([#2354](https://github.com/brianmayclone/anyos/issues/2354)).
- `tests/compat/windows_desktop_restart.c`: threads that wait in `GetMessage`,
  `MsgWaitForMultipleObjects` and `SendMessage` while somebody ends the desktop,
  the second `compositor` in the output of `ps vax`. Afterwards the login screen
  appears, nothing of the program is left, no processor is busy, and a Windows
  program starts again. Repeat it in the same guest.
- `windows_waits_are_woken` in the kernel tests.
