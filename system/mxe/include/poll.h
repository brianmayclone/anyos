/* Part of the macOS interface that MXE provides. Written from its public
 * documentation; not copied from an SDK. */
#pragma once
#include <sys/cdefs.h>
struct pollfd { int fd; short events, revents; };
typedef unsigned int nfds_t;
#define POLLIN 1
#define POLLPRI 2
#define POLLOUT 4
#define POLLERR 8
#define POLLHUP 0x10
#define POLLNVAL 0x20
__BEGIN_DECLS
int poll(struct pollfd *, nfds_t, int);
__END_DECLS
