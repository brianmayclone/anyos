# `aos`: commands of anyOS from other systems

`aos COMMAND ARGUMENTS...` runs a command of anyOS from a program for Linux,
Windows or macOS. `aos` alone opens the shell of anyOS. The command runs as the
user who is signed in, with the rights of that user and never with more.

```sh
aos sysinfo --power
aos ps | grep Finder
aos ifconfig --health > report.txt
```

Input, output, errors, exit code, Ctrl+C, pipes and redirection work as with any
other command. The working folder is the one of the caller. Arguments are passed
as a list and never read by a shell. Relative names therefore mean the same files.
Names that begin with `/` are those of anyOS and are not translated. `aos --help`
explains it.

| Exit code | Meaning |
| --- | --- |
| 126 | Not allowed, or the command could not be started |
| 127 | There is no such command |
| 130 | Ctrl+C |

## The question

The first time, the desktop asks whether this program may run commands of anyOS:
**No**, **Once** (this command), **While it runs** or **Always**. While it runs
means the program that was started and what it starts itself, until that program
has ended. The question names the
program that the user started, not the tool that it calls, and shows the arguments
it was started with. Whoever starts a program from a shell of Linux sees the name
of that shell: the answer is for all that runs in it.

**Always** is offered only if later starts do the same: nobody but an administrator
can change the program and the files in its arguments, all arguments are plain
options or such files, and it is no shell, interpreter or terminal. After an update
of the program it asks again. After **No**, the same program cannot ask again for a
minute, with `sudo` neither. Settings > Apps lists the programs with **Always** and takes it back.

## Who can use it

The kernel knows which sign-in at this computer a program comes from
([`task/commands.rs`](../kernel/src/task/commands.rs)). A program cannot say it
itself. Without a question it refuses

- services, sign-ins over the network, and everything after the user has signed out
- programs that became another user, and sandboxes
- the account for Windows installers and visits of Remote Driver Assistance
- Android apps

With root signed in, commands run as the Linux user of root (59999), which is no
administrator. They can still show information such as `sysinfo` or `dmesg`.

`aos sudo COMMAND` runs one command as root. The desktop shows the whole command
and which program asks, and wants the password of an administrator every time. It accepts only
programs that nobody else can change.

## The call

Small starters make it: [`aos.c`](../bin/lxe/linux/aos.c) for Linux,
[`aos.rs`](../system/mxe/runtime/src/aos.rs) in the host of macOS programs,
[`aos.c`](../libs/libwxecore/win32/aos.c) for Windows. All use
[`handlers/commands.rs`](../kernel/src/syscall/handlers/commands.rs), on Linux with
call 0x4159434d and on Windows with 0x0340. It gives the command the three
streams of the caller. The command ends when its caller ends.
