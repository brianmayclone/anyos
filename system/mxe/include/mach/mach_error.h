/* Part of the macOS interface that MXE provides. Written from its public
 * documentation; not copied from an SDK. */
#pragma once
#include <sys/cdefs.h>
#include <mach/kern_return.h>
__BEGIN_DECLS
char *mach_error_string(kern_return_t);
__END_DECLS
