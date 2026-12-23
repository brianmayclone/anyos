/* Part of the macOS interface that MXE provides. Written from its public
 * documentation; not copied from an SDK. */
#pragma once
#include <sys/cdefs.h>

#include <sys/_timespec.h>
#include <sys/_timeval.h>
#define FD_SETSIZE 1024
#define NFDBITS 32
#define NBBY 8
typedef __int32_t fd_mask;
typedef struct { __int32_t fds_bits[32]; } fd_set;
#define FD_SET(n, p) ((p)->fds_bits[(n) / 32] |= (__int32_t)(1U << ((n) % 32)))
#define FD_CLR(n, p) ((p)->fds_bits[(n) / 32] &= ~(__int32_t)(1U << ((n) % 32)))
#define FD_ISSET(n, p) (((p)->fds_bits[(n) / 32] >> ((n) % 32)) & 1)
#define FD_ZERO(p) __builtin_memset((p), 0, sizeof(fd_set))
__BEGIN_DECLS

int select(int, fd_set *, fd_set *, fd_set *, struct timeval *); int pselect(int, fd_set *, fd_set *, fd_set *, const struct timespec *, const __uint32_t *);
__END_DECLS
