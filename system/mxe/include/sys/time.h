/* Part of the macOS interface that MXE provides. Written from its public
 * documentation; not copied from an SDK. */
#pragma once
#include <sys/cdefs.h>

#include <sys/_timespec.h>
#include <sys/_timeval.h>
#include <sys/select.h>
#include <time.h>
struct timezone { int tz_minuteswest, tz_dsttime; }; struct itimerval { struct timeval it_interval, it_value; };
#define ITIMER_REAL 0
#define ITIMER_VIRTUAL 1
#define ITIMER_PROF 2
__BEGIN_DECLS

int gettimeofday(struct timeval *, void *); int utimes(const char *, const struct timeval *); int futimes(int, const struct timeval *);
int setitimer(int, const struct itimerval *, struct itimerval *); int getitimer(int, struct itimerval *);
__END_DECLS
