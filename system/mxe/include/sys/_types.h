/* Part of the macOS interface that MXE provides. Written from its public
 * documentation; not copied from an SDK. */
#pragma once
#include <sys/cdefs.h>

typedef signed char __int8_t; typedef unsigned char __uint8_t;
typedef short __int16_t; typedef unsigned short __uint16_t;
typedef int __int32_t; typedef unsigned int __uint32_t;
typedef long long __int64_t; typedef unsigned long long __uint64_t;
typedef long __darwin_ssize_t; typedef long __darwin_time_t; typedef long __darwin_intptr_t;
typedef unsigned long __darwin_size_t; typedef unsigned long __darwin_clock_t;
typedef int __darwin_wint_t; typedef int __darwin_ct_rune_t; typedef int __darwin_rune_t;
typedef __uint32_t __darwin_wctype_t; typedef int __darwin_wctrans_t;
/* The C++ names of functions contain the name of this type. */
typedef union { char __mbstate8[128]; long long _mbstateL; } __mbstate_t;
typedef __mbstate_t __darwin_mbstate_t;
typedef __uint32_t __darwin_natural_t, __darwin_mach_port_name_t, __darwin_mach_port_t;
