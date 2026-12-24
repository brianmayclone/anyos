/* Part of the macOS interface that MXE provides. Written from the public
   documentation. */
#pragma once
#include <sys/cdefs.h>
#include <sys/types.h>
struct utimbuf { time_t actime, modtime; };
__BEGIN_DECLS
int utime(const char *, const struct utimbuf *);
__END_DECLS
