/* Part of the macOS interface that MXE provides. Written from the public
   documentation. */
#pragma once
#include <sys/cdefs.h>
#include <sys/types.h>
#include <termios.h>
#include <sys/ioctl.h>
__BEGIN_DECLS
int openpty(int *, int *, char *, struct termios *, struct winsize *); int login_tty(int);
pid_t forkpty(int *, char *, struct termios *, struct winsize *);
__END_DECLS
