/* Part of the macOS interface that MXE provides. Written from its public
 * documentation; not copied from an SDK. */
#pragma once
#include <sys/cdefs.h>

#include <sys/_timespec.h>
struct sched_param { int sched_priority; char __opaque[4]; };
#define SCHED_OTHER 1
#define SCHED_FIFO 4
#define SCHED_RR 2
__BEGIN_DECLS

int sched_yield(void); int sched_get_priority_min(int); int sched_get_priority_max(int);
__END_DECLS
