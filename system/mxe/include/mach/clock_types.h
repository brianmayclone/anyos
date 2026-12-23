/* Part of the macOS interface that MXE provides. Written from its public
 * documentation; not copied from an SDK. */
#pragma once
typedef int clock_res_t; typedef struct mach_timespec { unsigned tv_sec; clock_res_t tv_nsec; } mach_timespec_t;
#define NSEC_PER_USEC 1000ull
#ifndef NSEC_PER_SEC
#define NSEC_PER_SEC 1000000000ull
#define NSEC_PER_MSEC 1000000ull
#define USEC_PER_SEC 1000000ull
#endif
