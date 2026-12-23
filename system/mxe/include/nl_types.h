/* Part of the macOS interface that MXE provides. Written from its public
 * documentation; not copied from an SDK. */
#pragma once
#include <sys/cdefs.h>
typedef void *nl_catd; typedef int nl_item;
#define NL_SETD 1
#define NL_CAT_LOCALE 1
__BEGIN_DECLS
nl_catd catopen(const char *, int); char *catgets(nl_catd, int, int, const char *); int catclose(nl_catd);
__END_DECLS
