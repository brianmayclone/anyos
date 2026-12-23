/* Part of the macOS interface that MXE provides. Written from its public
 * documentation; not copied from an SDK. */
#pragma once
#include <sys/cdefs.h>

#include <sys/_types.h>
#include <stddef.h>
typedef struct { __darwin_rune_t __min, __max, __map; __uint32_t *__types; } _RuneEntry;
typedef struct { int __nranges; _RuneEntry *__ranges; } _RuneRange;
typedef struct { char __name[14]; __uint32_t __mask; } _RuneCharClass;
typedef struct {
  char __magic[8], __encoding[32];
  __darwin_rune_t (*__sgetrune)(const char *, size_t, char const **);
  int (*__sputrune)(__darwin_rune_t, char *, size_t, char **);
  __darwin_rune_t __invalid_rune;
  __uint32_t __runetype[256];
  __darwin_rune_t __maplower[256], __mapupper[256];
  _RuneRange __runetype_ext, __maplower_ext, __mapupper_ext;
  void *__variable; int __variable_len, __ncharclasses; _RuneCharClass *__charclasses;
} _RuneLocale;
__BEGIN_DECLS

extern _RuneLocale _DefaultRuneLocale, *_CurrentRuneLocale;
__END_DECLS
