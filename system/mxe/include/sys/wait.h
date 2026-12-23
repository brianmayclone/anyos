/* Part of the macOS interface that MXE provides. Written from its public
 * documentation; not copied from an SDK. */
#pragma once
#include <sys/types.h>
#define WNOHANG 1
#define WUNTRACED 2
#define WCONTINUED 0x10
#define _WSTATUS(x) ((x) & 0x7f)
#define WIFEXITED(x) (_WSTATUS(x) == 0)
#define WEXITSTATUS(x) ((x) >> 8 & 0xff)
#define WIFSTOPPED(x) (_WSTATUS(x) == 0x7f && WSTOPSIG(x) != 0x13)
#define WSTOPSIG(x) ((x) >> 8)
#define WIFCONTINUED(x) (_WSTATUS(x) == 0x7f && WSTOPSIG(x) == 0x13)
#define WIFSIGNALED(x) (_WSTATUS(x) != 0x7f && _WSTATUS(x) != 0)
#define WTERMSIG(x) _WSTATUS(x)
#define WCOREDUMP(x) ((x) & 0x80)
__BEGIN_DECLS
pid_t wait(int *); pid_t waitpid(pid_t, int *, int);
struct rusage; pid_t wait3(int *, int, struct rusage *); pid_t wait4(pid_t, int *, int, struct rusage *);
__END_DECLS
