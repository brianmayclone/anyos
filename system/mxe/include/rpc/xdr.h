/* MXE's LP64 stream interface for the XDR wire format. */
#pragma once
#include <stdint.h>
#include <stdio.h>

__BEGIN_DECLS
typedef int bool_t;
enum xdr_op { XDR_ENCODE, XDR_DECODE, XDR_FREE };
typedef struct __rpc_xdr XDR;
struct xdr_ops {
    bool_t (*x_getlong)(XDR *, int *);
    bool_t (*x_putlong)(XDR *, const int *);
    bool_t (*x_getbytes)(XDR *, char *, unsigned);
    bool_t (*x_putbytes)(XDR *, const char *, unsigned);
    unsigned (*x_getpostn)(XDR *);
    bool_t (*x_setpostn)(XDR *, unsigned);
    int32_t *(*x_inline)(XDR *, unsigned);
    void (*x_destroy)(XDR *);
    bool_t (*x_control)(XDR *, int, void *);
};
struct __rpc_xdr {
    enum xdr_op x_op;
    const struct xdr_ops *x_ops;
    char *x_public;
    void *x_private;
    char *x_base;
    unsigned x_handy;
};
static inline unsigned xdr_getpos(XDR *x) { return x->x_ops->x_getpostn(x); }
static inline bool_t xdr_setpos(XDR *x, unsigned n) { return x->x_ops->x_setpostn(x, n); }
static inline void xdr_destroy(XDR *x) { if (x->x_ops->x_destroy) x->x_ops->x_destroy(x); }
void xdrmem_create(XDR *, char *, unsigned, enum xdr_op);
void xdrstdio_create(XDR *, FILE *, enum xdr_op);
bool_t xdr_int(XDR *, int *);
bool_t xdr_double(XDR *, double *);
bool_t xdr_bytes(XDR *, char **, unsigned *, unsigned);
bool_t xdr_string(XDR *, char **, unsigned);
__END_DECLS
