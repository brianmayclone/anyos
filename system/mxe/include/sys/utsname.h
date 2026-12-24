/* Part of the macOS interface that MXE provides. Written from the public
   documentation. */
#pragma once
#include <sys/cdefs.h>
#include <sys/types.h>
struct utsname { char sysname[256], nodename[256], release[256], version[256], machine[256]; };
__BEGIN_DECLS
int uname(struct utsname *);
__END_DECLS
