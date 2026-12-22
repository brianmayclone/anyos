// SPDX-License-Identifier: MIT
// Checked PE32 Automation signature metadata. See src/automation_abi.rs.
// The registry blob carries no pointers and must match the requested IID.
#ifndef WXE_AUTOMATION_ABI_H
#define WXE_AUTOMATION_ABI_H

#define WXE_ABI_MAX_ARGS 8
#define WXE_ABI_MAX_SLOTS 64
#define WXE_ABI_MAX_BYTES 2304

typedef struct {
    unsigned char vt, flags, pointers, words;
} WxeParam;
typedef struct {
    int dispid;
    unsigned char slot, invoke, count, words; // stack words excluding this
    WxeParam args[WXE_ABI_MAX_ARGS];
} WxeMethod;
typedef struct {
    unsigned char iid[16];
    unsigned char slots, count, reserved[2];
    WxeMethod methods[WXE_ABI_MAX_SLOTS - 7];
} WxeInterface;

_Static_assert(sizeof(WxeMethod) == 40, "Automation metadata layout");
_Static_assert(sizeof(WxeInterface) + 4 == WXE_ABI_MAX_BYTES, "Automation metadata limit");

static inline int wxe_abi_valid_param(const WxeParam *p) {
    if (!p || p->words != 1) return 0;
    // The value codec can represent only a null typed interface pointer.
    if (p->vt == 29) return p->flags == 1 && p->pointers == 1;
    switch (p->vt) {
    case 2: case 3: case 4: case 8: case 10: case 11:
    case 16: case 17: case 18: case 19: case 22: case 23: case 25:
        return (p->flags == 1 && !p->pointers) ||
               ((p->flags == 2 || p->flags == 10) && p->pointers == 1);
    default: return 0;
    }
}

static inline int wxe_abi_valid_method(const WxeMethod *m) {
    if (!m || m->slot < 7 || m->slot >= WXE_ABI_MAX_SLOTS ||
        m->count > WXE_ABI_MAX_ARGS || m->words != m->count) return 0;
    if (m->invoke != 1 && m->invoke != 2 && m->invoke != 4 && m->invoke != 8) return 0;
    for (unsigned i = 0; i < WXE_ABI_MAX_ARGS; ++i) {
        const WxeParam *p = &m->args[i];
        if (i < m->count) {
            if (!wxe_abi_valid_param(p) || (p->flags == 10 && i + 1 != m->count)) return 0;
        } else if (p->vt || p->flags || p->pointers || p->words) return 0;
    }
    return 1;
}

// Registry blobs are little-endian. Copy from potentially unaligned storage.
// On failure the output is unusable, including after a partial decode.
static inline int wxe_abi_decode(WxeInterface *out, const void *iid,
                                 const void *data, unsigned len) {
    if (!out) return 0;
    out->count = out->slots = 0;
    const unsigned char *b = (const unsigned char *)data;
    const unsigned char *id = (const unsigned char *)iid;
    if (!id || !b || len < 24 || len > WXE_ABI_MAX_BYTES ||
        b[0] != 'W' || b[1] != 'X' || b[2] != 'A' || b[3] != 1 ||
        b[20] > WXE_ABI_MAX_SLOTS || !b[21] || b[20] != b[21] + 7 ||
        b[22] || b[23] || len != 24u + 40u * b[21]) return 0;
    unsigned nonzero = 0;
    for (unsigned i = 0; i < 16; ++i) {
        if (id[i] != b[4 + i]) return 0;
        nonzero |= id[i];
        out->iid[i] = id[i];
    }
    if (!nonzero) return 0;
    for (unsigned i = 0; i < b[21]; ++i) {
        WxeMethod *m = &out->methods[i];
        unsigned char *raw = (unsigned char *)m;
        for (unsigned j = 0; j < sizeof(*m); ++j) raw[j] = b[24 + i * 40 + j];
        if (m->slot != i + 7 || !wxe_abi_valid_method(m)) return 0;
    }
    out->reserved[0] = out->reserved[1] = 0;
    out->slots = b[20];
    out->count = b[21];
    return 1;
}

static inline const WxeMethod *wxe_abi_method(const WxeInterface *iface, unsigned slot) {
    if (!iface || iface->slots > WXE_ABI_MAX_SLOTS || iface->slots != iface->count + 7 ||
        slot < 7 || slot >= iface->slots) return 0;
    const WxeMethod *m = &iface->methods[slot - 7];
    return m->slot == slot && wxe_abi_valid_method(m) ? m : 0;
}
#endif
