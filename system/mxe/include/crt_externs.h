/* Part of the macOS interface that MXE provides. Written from its public
 * documentation; not copied from an SDK. */
#pragma once
#include <sys/cdefs.h>
__BEGIN_DECLS
char ***_NSGetArgv(void); int *_NSGetArgc(void); char ***_NSGetEnviron(void); char **_NSGetProgname(void); struct mach_header_64 *_NSGetMachExecuteHeader(void);
__END_DECLS
