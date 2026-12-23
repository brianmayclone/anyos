/* Part of the macOS interface that MXE provides. Written from its public
 * documentation; not copied from an SDK. */
#pragma once
#include <mach-o/loader.h>
#include <stdint.h>
__BEGIN_DECLS
const struct section_64 *getsectbynamefromheader_64(const struct mach_header_64 *, const char *, const char *); const struct section_64 *getsectbyname(const char *, const char *);
const struct segment_command_64 *getsegbyname(const char *); uint8_t *getsectiondata(const struct mach_header_64 *, const char *, const char *, unsigned long *); uint8_t *getsegmentdata(const struct mach_header_64 *, const char *, unsigned long *);
char *getsectdata(const char *, const char *, unsigned long *);
struct mach_header; struct section; const struct section *getsectbynamefromheader(const struct mach_header *, const char *, const char *);
__END_DECLS
