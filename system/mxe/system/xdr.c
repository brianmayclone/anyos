// XDR uses big-endian four-byte units, including on 64-bit systems.
// Keep the operations in guest code so callers can also invoke them directly.
#include <rpc/xdr.h>
#include <limits.h>
#include <stdlib.h>
#include <string.h>

static void *take(XDR *x, unsigned n) {
    char *p = x->x_private;
    if (!p || n > x->x_handy) return NULL;
    x->x_private = p + n;
    x->x_handy -= n;
    return p;
}
static int read_mem(XDR *x, char *out, unsigned n) {
    void *p = take(x, n);
    if (!p) return 0;
    memmove(out, p, n);
    return 1;
}
static int write_mem(XDR *x, const char *in, unsigned n) {
    void *p = take(x, n);
    if (!p) return 0;
    memmove(p, in, n);
    return 1;
}
static unsigned tell_mem(XDR *x) { return (uintptr_t)x->x_private - (uintptr_t)x->x_base; }
static int seek_mem(XDR *x, unsigned pos) {
    unsigned size = tell_mem(x) + x->x_handy;
    if (!x->x_base || pos > size) return 0;
    x->x_handy = size - pos;
    x->x_private = x->x_base + pos;
    return 1;
}
static int32_t *inline_mem(XDR *x, unsigned n) {
    return (uintptr_t)x->x_private % 4 ? NULL : take(x, n);
}
static void done_mem(XDR *x) { (void)x; }

static int read_file(XDR *x, char *out, unsigned n) { return fread(out, 1, n, x->x_private) == n; }
static int write_file(XDR *x, const char *in, unsigned n) { return fwrite(in, 1, n, x->x_private) == n; }
static unsigned tell_file(XDR *x) {
    long pos = ftell(x->x_private);
    return pos < 0 || pos > UINT_MAX ? UINT_MAX : (unsigned)pos;
}
static int seek_file(XDR *x, unsigned pos) { return fseek(x->x_private, pos, SEEK_SET) == 0; }
static int32_t *inline_file(XDR *x, unsigned n) { (void)x; (void)n; return NULL; }
static void done_file(XDR *x) { if (x->x_op == XDR_ENCODE) fflush(x->x_private); }
static int control(XDR *x, int cmd, void *arg) { (void)x; (void)cmd; (void)arg; return 0; }

static int get_word(XDR *x, int *out) {
    uint32_t bits;
    if (!x->x_ops->x_getbytes(x, (char *)&bits, 4)) return 0;
    *out = (int)__builtin_bswap32(bits);
    return 1;
}
static int put_word(XDR *x, const int *in) {
    uint32_t bits = __builtin_bswap32((uint32_t)*in);
    return x->x_ops->x_putbytes(x, (const char *)&bits, 4);
}
static const struct xdr_ops memory = {
    get_word, put_word, read_mem, write_mem, tell_mem, seek_mem, inline_mem, done_mem, control
};
static const struct xdr_ops stream = {
    get_word, put_word, read_file, write_file, tell_file, seek_file, inline_file, done_file, control
};
void xdrmem_create(XDR *x, char *p, unsigned size, enum xdr_op op) {
    *x = (XDR){op, &memory, NULL, p, p, size};
}
void xdrstdio_create(XDR *x, FILE *file, enum xdr_op op) {
    *x = (XDR){op, &stream, NULL, file, NULL, 0};
}
int xdr_int(XDR *x, int *value) {
    if (x->x_op == XDR_ENCODE) return x->x_ops->x_putlong(x, value);
    if (x->x_op == XDR_DECODE) return x->x_ops->x_getlong(x, value);
    return x->x_op == XDR_FREE;
}
int xdr_double(XDR *x, double *value) {
    uint64_t bits;
    if (x->x_op == XDR_ENCODE) {
        memcpy(&bits, value, 8);
        int hi = (int)(bits >> 32), lo = (int)bits;
        return xdr_int(x, &hi) && xdr_int(x, &lo);
    }
    if (x->x_op == XDR_DECODE) {
        int hi, lo;
        if (!xdr_int(x, &hi) || !xdr_int(x, &lo)) return 0;
        bits = ((uint64_t)(uint32_t)hi << 32) | (uint32_t)lo;
        memcpy(value, &bits, 8);
        return 1;
    }
    return x->x_op == XDR_FREE;
}

// A counted byte sequence and a string differ only in the local terminator.
static int counted(XDR *x, char **data, unsigned *size, unsigned limit) {
    if (x->x_op == XDR_FREE) {
        free(*data);
        *data = NULL;
        return 1;
    }
    char padding[3] = {0};
    if (x->x_op == XDR_ENCODE) {
        if (!*data && (!size || *size)) return 0;
        size_t length = size ? *size : strlen(*data);
        if (length > limit) return 0;
        int word = (int)length;
        unsigned n = (unsigned)length, pad = -n & 3;
        return xdr_int(x, &word) && (!n || x->x_ops->x_putbytes(x, *data, n)) &&
               (!pad || x->x_ops->x_putbytes(x, padding, pad));
    }
    int word;
    if (x->x_op != XDR_DECODE || !xdr_int(x, &word) || (unsigned)word > limit) return 0;
    unsigned n = (unsigned)word, pad = -n & 3;
    if (x->x_ops == &memory && (uint64_t)n + pad > x->x_handy) return 0;
    if (!n && size) { *size = 0; return 1; }
    char *p = *data ? *data : malloc((size_t)n + !size);
    if (!p) return 0;
    if ((n && !x->x_ops->x_getbytes(x, p, n)) || (pad && !x->x_ops->x_getbytes(x, padding, pad))) {
        if (!*data) free(p);
        return 0;
    }
    if (size) *size = n;
    else p[n] = 0;
    *data = p;
    return 1;
}
int xdr_bytes(XDR *x, char **data, unsigned *size, unsigned limit) {
    if (!size && x->x_op != XDR_FREE) return 0;
    return counted(x, data, size, limit);
}
int xdr_string(XDR *x, char **data, unsigned limit) { return counted(x, data, NULL, limit); }
