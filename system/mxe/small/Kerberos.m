// The rest of the ticket functions, see GSS.m.
#include <stdint.h>
#include <stddef.h>
typedef struct { size_t n; void *p; } Text; typedef struct { uint32_t n; void *p; } Name; enum { NO_CONTEXT = 8 << 16 };
static Name host = {10, "\x2a\x86\x48\x86\xf7\x12\x01\x02\x01\x04"}, user = {10, "\x2a\x86\x48\x86\xf7\x12\x01\x02\x01\x01"}; Name *GSS_C_NT_HOSTBASED_SERVICE = &host, *GSS_C_NT_USER_NAME = &user;
#define SAY if (m) *m = 0
uint32_t gss_display_name(uint32_t *m, void *n, Text *t, void **k) { SAY; if (t) { t->n = 0; t->p = NULL; } return 2 << 16; } uint32_t gss_indicate_mechs(uint32_t *m, void **s) { SAY; if (s) *s = NULL; return 0; } uint32_t gss_inquire_context(uint32_t *m, void *c, void **a, void **b, uint32_t *l, void **k, uint32_t *f, int *h, int *o) { SAY; return NO_CONTEXT; }
uint32_t gss_wrap(uint32_t *m, void *c, int s, uint32_t q, Text *in, int *y, Text *out) { SAY; return NO_CONTEXT; } uint32_t gss_unwrap(uint32_t *m, void *c, Text *in, Text *out, int *y, uint32_t *q) { SAY; return NO_CONTEXT; } uint32_t gss_wrap_size_limit(uint32_t *m, void *c, int s, uint32_t q, uint32_t n, uint32_t *most) { SAY; return NO_CONTEXT; }
