/* Part of the macOS interface that MXE provides. Written from its public
 * documentation; not copied from an SDK. */
#pragma once
#include <sys/types.h>
#define CTL_KERN 1
#define CTL_VM 2
#define CTL_NET 4
#define CTL_HW 6
#define KERN_OSTYPE 1
#define KERN_OSRELEASE 2
#define KERN_VERSION 4
#define KERN_ARGMAX 8
#define KERN_HOSTNAME 10
#define KERN_PROC 14
#define KERN_BOOTTIME 21
#define KERN_PROCARGS2 49
#define KERN_USRSTACK64 59
#define KERN_USRSTACK KERN_USRSTACK64
#define KERN_OSVERSION 65
#define KERN_MAXFILESPERPROC 29
#define KERN_PROC_ALL 0
#define KERN_PROC_PID 1
#define HW_MACHINE 1
#define HW_MODEL 2
#define HW_NCPU 3
#define HW_PAGESIZE 7
#define HW_MEMSIZE 24
#define HW_AVAILCPU 25
__BEGIN_DECLS
int sysctl(int *, unsigned, void *, size_t *, void *, size_t); int sysctlbyname(const char *, void *, size_t *, void *, size_t);
__END_DECLS
