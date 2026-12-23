/* Part of the macOS interface that MXE provides. Written from its public
 * documentation; not copied from an SDK. */
#pragma once
#include <sys/cdefs.h>
#include <stddef.h>
__BEGIN_DECLS

size_t malloc_size(const void *); size_t malloc_good_size(size_t);
__END_DECLS
