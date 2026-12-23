/* Part of the macOS interface that MXE provides. Written from its public
 * documentation; not copied from an SDK. */
#pragma once
#include <mach/machine.h>
#include <mach-o/fat.h>
typedef struct { const char *name; cpu_type_t cputype; cpu_subtype_t cpusubtype; int byteorder; const char *description; } NXArchInfo;
__BEGIN_DECLS
const NXArchInfo *NXGetLocalArchInfo(void); const NXArchInfo *NXGetArchInfoFromName(const char *); const NXArchInfo *NXGetArchInfoFromCpuType(cpu_type_t, cpu_subtype_t); struct fat_arch *NXFindBestFatArch(cpu_type_t, cpu_subtype_t, struct fat_arch *, uint32_t);
__END_DECLS
