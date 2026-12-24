/* Part of the macOS interface that MXE provides. Written from the documentation. */
#pragma once
#include <sys/cdefs.h>
#include <stddef.h>
__BEGIN_DECLS
typedef void *iconv_t;
iconv_t iconv_open(const char *to, const char *from);
size_t iconv(iconv_t c, char **restrict in, size_t *restrict in_left, char **restrict out, size_t *restrict out_left);
int iconv_close(iconv_t c);
__END_DECLS
