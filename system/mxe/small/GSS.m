// Sign-on with tickets (Kerberos). There are none, so programs use a password.
#include <stdint.h>
#include <stdlib.h>
typedef struct { size_t n; void *p; } Text; typedef struct { uint32_t n; void *p; } Name; enum { NO_CREDENTIAL = 7 << 16 };
static Name host = {10, "\x2a\x86\x48\x86\xf7\x12\x01\x02\x01\x04"}; Name *__gss_c_nt_hostbased_service_oid_desc_pointer = &host; Name __gss_c_nt_hostbased_service_oid_desc = {10, "\x2a\x86\x48\x86\xf7\x12\x01\x02\x01\x04"};
#define SAY if (m) *m = 0
uint32_t gss_acquire_cred(uint32_t *m, void *n, uint32_t t, void *o, int u, void **c, void **a, uint32_t *r) { SAY; if (c) *c = NULL; return NO_CREDENTIAL; } uint32_t gss_release_cred(uint32_t *m, void **c) { SAY; if (c) *c = NULL; return 0; }
uint32_t gss_import_name(uint32_t *m, Text *t, Name *k, void **n) { SAY; if (n) *n = NULL; return NO_CREDENTIAL; } uint32_t gss_release_name(uint32_t *m, void **n) { SAY; if (n) *n = NULL; return 0; } uint32_t gss_release_buffer(uint32_t *m, Text *t) { SAY; if (t) { free(t->p); t->p = NULL; t->n = 0; } return 0; }
uint32_t gss_delete_sec_context(uint32_t *m, void **c, Text *t) { SAY; if (c) *c = NULL; return 0; } uint32_t gss_display_status(uint32_t *m, uint32_t v, int k, void *o, uint32_t *next, Text *t) { SAY; if (next) *next = 0; if (t) { t->p = NULL; t->n = 0; } return 0; }
uint32_t gss_init_sec_context(uint32_t *m, void *c, void **x, void *n, void *o, uint32_t f, uint32_t l, void *b, Text *in, void **a, Text *out, uint32_t *rf, uint32_t *rt) { SAY; if (out) { out->p = NULL; out->n = 0; } return NO_CREDENTIAL; }
