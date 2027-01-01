/* Part of the macOS interface that MXE provides. Written from its public
 * documentation; not copied from an SDK. */
#pragma once
#include <sys/cdefs.h>
#include <xlocale.h>
typedef int nl_item;
#define CODESET 0
#define D_T_FMT 1
#define D_FMT 2
#define T_FMT 3
#define RADIXCHAR 50
#define THOUSEP 51
__BEGIN_DECLS
char *nl_langinfo(nl_item);
char *nl_langinfo_l(nl_item, locale_t);
__END_DECLS
