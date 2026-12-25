// The older interface to the log of the system. Nobody collects its messages
// here: they can be made and sent, and are gone then.
#include <asl.h>
#include <stdlib.h>
struct message { int unused; };
void *asl_new(unsigned type) { return calloc(1, sizeof(struct message)); }
void *asl_open(const char *name, const char *facility, unsigned options) { return calloc(1, sizeof(struct message)); }
int asl_set(void *m, const char *key, const char *value) { return 0; }
int asl_send(void *client, void *m) { return 0; }
void asl_free(void *m) { free(m); }
void asl_close(void *client) { free(client); }
