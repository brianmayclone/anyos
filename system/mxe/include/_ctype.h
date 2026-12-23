/* Part of the macOS interface that MXE provides. Written from its public
 * documentation; not copied from an SDK. */
#pragma once
#include <sys/cdefs.h>

#include <runetype.h>
#define _CTYPE_A 0x100L
#define _CTYPE_C 0x200L
#define _CTYPE_D 0x400L
#define _CTYPE_G 0x800L
#define _CTYPE_L 0x1000L
#define _CTYPE_P 0x2000L
#define _CTYPE_S 0x4000L
#define _CTYPE_U 0x8000L
#define _CTYPE_X 0x10000L
#define _CTYPE_B 0x20000L
#define _CTYPE_R 0x40000L
#define _CTYPE_I 0x80000L
#define _CTYPE_T 0x100000L
#define _CTYPE_Q 0x200000L
__BEGIN_DECLS

int __maskrune(__darwin_ct_rune_t, unsigned long); int __istype(__darwin_ct_rune_t, unsigned long);
__darwin_ct_rune_t __tolower(__darwin_ct_rune_t); __darwin_ct_rune_t __toupper(__darwin_ct_rune_t);
__END_DECLS
