/* Part of the macOS interface that MXE provides. Written from its public
 * documentation; not copied from an SDK. */
#pragma once
#define ASL_LEVEL_EMERG 0
#define ASL_LEVEL_ERR 3
#define ASL_LEVEL_WARNING 4
#define ASL_LEVEL_DEBUG 7
#include <sys/cdefs.h>
__BEGIN_DECLS
void *asl_new(unsigned type); void *asl_open(const char *name, const char *facility, unsigned options); int asl_set(void *message, const char *key, const char *value);
int asl_send(void *client, void *message); void asl_free(void *message); void asl_close(void *client);
__END_DECLS
