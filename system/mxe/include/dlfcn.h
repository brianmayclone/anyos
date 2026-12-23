/* Part of the macOS interface that MXE provides. Written from its public
 * documentation; not copied from an SDK. */
#pragma once
#include <sys/cdefs.h>

typedef struct dl_info { const char *dli_fname; void *dli_fbase; const char *dli_sname; void *dli_saddr; } Dl_info;
#define RTLD_LAZY 1
#define RTLD_NOW 2
#define RTLD_LOCAL 4
#define RTLD_GLOBAL 8
#define RTLD_NOLOAD 0x10
#define RTLD_FIRST 0x100
#define RTLD_NEXT ((void *)-1)
#define RTLD_DEFAULT ((void *)-2)
#define RTLD_SELF ((void *)-3)
#define RTLD_MAIN_ONLY ((void *)-5)
#ifdef __cplusplus
#define __DLBOOL bool
#else
#define __DLBOOL _Bool
#endif
__BEGIN_DECLS

int dlclose(void *); __DLBOOL dlopen_preflight(const char *); char *dlerror(void); void *dlopen(const char *, int); void *dlsym(void *, const char *); int dladdr(const void *, Dl_info *);
__END_DECLS
