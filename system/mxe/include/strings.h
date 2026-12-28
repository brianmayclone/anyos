/* Part of the macOS interface that MXE provides. Written from its public
 * documentation; not copied from an SDK. */
#pragma once
#include <sys/cdefs.h>

#include <stddef.h>
#include <string.h>
__BEGIN_DECLS
char *index(const char *, int); char *rindex(const char *, int);
int fls(int); int flsl(long); int flsll(long long); int ffsl(long); int ffsll(long long);
__END_DECLS
