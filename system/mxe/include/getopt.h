/* Part of the macOS interface that MXE provides. Written from its public
 * documentation; not copied from an SDK. */
#pragma once
#include <unistd.h>
struct option { const char *name; int has_arg; int *flag; int val; };
enum { no_argument, required_argument, optional_argument };
__BEGIN_DECLS
int getopt_long(int, char *const *, const char *, const struct option *, int *), getopt_long_only(int, char *const *, const char *, const struct option *, int *);
__END_DECLS
