/* Part of the macOS interface that MXE provides. Written from its public
 * documentation; not copied from an SDK. */
#pragma once
#include <sys/cdefs.h>

#include <stdint.h>
typedef struct mach_timebase_info { __uint32_t numer, denom; } mach_timebase_info_data_t, *mach_timebase_info_t;
__BEGIN_DECLS

int mach_timebase_info(mach_timebase_info_t); __uint64_t mach_absolute_time(void); __uint64_t mach_continuous_time(void); int mach_wait_until(__uint64_t);
__END_DECLS
