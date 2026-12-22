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

static inline int wxe_abi_valid_param_local(const WxeParam *p) {
    if (!p || p->words != 1) return 0;
    if (p->vt == 12) return p->flags == 17 && p->pointers == 1;
    if (p->vt == 13) return p->flags == 1 && !p->pointers;
    if (p->vt == 29 && p->pointers == 2) return p->flags == 10;
    return wxe_abi_valid_param(p);
}

// Only embedded TypeInfo calls may directly borrow caller-owned in/out storage.
enum { WXE_ABI_TYPEINFO = 2 };
static inline int wxe_abi_method_valid_for(const WxeMethod *m, int local) {
    if (!m || m->slot < (local ? 3 : 7) || m->slot >= WXE_ABI_MAX_SLOTS ||
        m->count > WXE_ABI_MAX_ARGS || m->words != m->count) return 0;
    if (m->invoke != 1 && m->invoke != 2 && m->invoke != 4 && m->invoke != 8) return 0;
    // A dynamic interface result is meaningful only with a service ID
    // and a requested IID. Do not accept arbitrary void** output slots.
    if (local && m->args[0].vt == 72) {
        if (m->invoke != 1) return 0;
        if (m->slot == 3 && m->count == 3) {
            const WxeParam *out = &m->args[2];
            if (out->vt != 24 || out->flags != 2 || out->pointers != 2 || out->words != 1) return 0;
        } else if (m->slot == 4 && m->count == 4) {
            if (m->args[2].vt != 13 || m->args[3].vt != 3 || m->args[3].flags != 2) return 0;
        } else return 0;
    }
    for (unsigned i = 0; i < WXE_ABI_MAX_ARGS; ++i) {
        const WxeParam *p = &m->args[i];
        if (i < m->count) {
            // Only the broker has a copy-in/copy-out codec for LONG*.
            if (!local && p->vt == 3 && p->flags == 3 && p->pointers == 1 && p->words == 1)
                continue;
            if (local && m->args[0].vt == 72) {
                if (i < 2) {
                    if (p->vt != 72 || p->flags != 1 || p->pointers != 1 || p->words != 1) return 0;
                    continue;
                }
                if (m->slot == 3) continue;
            }
            if (local == WXE_ABI_TYPEINFO && p->words == 1 && p->pointers == 1 &&
                ((p->flags == 3 && (p->vt == 8 || p->vt == 12)) ||
                 (p->flags == 10 && p->vt == 12 && i + 1 == m->count))) continue;
            if (!(local ? wxe_abi_valid_param_local(p) : wxe_abi_valid_param(p))) return 0;
            if (p->flags == 10 && i + 1 != m->count) return 0;
        } else if (p->vt || p->flags || p->pointers || p->words) return 0;
    }
    return 1;
}

static inline int wxe_abi_valid_method(const WxeMethod *m) {
    return wxe_abi_method_valid_for(m, 0);
}

static inline unsigned wxe_abi_first_slot(const WxeInterface *iface) {
    if (!iface || iface->count > WXE_ABI_MAX_SLOTS - 7 || iface->count >= iface->slots ||
        iface->slots > WXE_ABI_MAX_SLOTS) return 0;
    unsigned first = iface->slots - iface->count;
    return (first == 7 || (first == 3 && iface->reserved[0] == 1)) ? first : 0;
}

static inline int wxe_abi_typed_result(const WxeMethod *m) {
    if (!m->count || m->count > WXE_ABI_MAX_ARGS) return 0;
    const WxeParam *last = &m->args[m->count - 1];
    return last->vt == 29 && last->flags == 10 && last->pointers == 2;
}

// Registry blobs are little-endian. Copy from potentially unaligned storage.
// On failure the output is unusable, including after a partial decode.
static inline int wxe_abi_decode_for(WxeInterface *out, const void *iid,
                                     const void *data, unsigned len, int local) {
    if (!out) return 0;
    out->count = out->slots = 0;
    const unsigned char *b = (const unsigned char *)data;
    const unsigned char *id = (const unsigned char *)iid;
    if (!id || !b || len < 24 || len > WXE_ABI_MAX_BYTES ||
        b[0] != 'W' || b[1] != 'X' || b[2] != (local == WXE_ABI_TYPEINFO ? 'T' : local ? 'L' : 'A') || b[3] != (local ? 2 : 1) ||
        b[20] > WXE_ABI_MAX_SLOTS || !b[21] || (b[20] != b[21] + 7 && !(local == 1 && b[20] == b[21] + 3)) ||
        (!local && b[22]) || b[23] || len != 24u + 40u * b[21] + 16u * b[22]) return 0;
    unsigned nonzero = 0;
    for (unsigned i = 0; i < 16; ++i) {
        if (id[i] != b[4 + i]) return 0;
        nonzero |= id[i];
        out->iid[i] = id[i];
    }
    if (!nonzero) return 0;
    unsigned first = b[20] - b[21], typed = 0;
    for (unsigned i = 0; i < b[21]; ++i) {
        WxeMethod *m = &out->methods[i];
        unsigned char *raw = (unsigned char *)m;
        for (unsigned j = 0; j < sizeof(*m); ++j) raw[j] = b[24 + i * 40 + j];
        if (m->slot != i + first || !wxe_abi_method_valid_for(m, local)) return 0;
        typed += wxe_abi_typed_result(m);
    }
    if (typed != b[22]) return 0;
    // The local service table is either QueryService alone or the complete
    // QueryService/Register/Revoke contract following IUnknown.
    if (local && first == 3 && (out->methods[0].args[0].vt == 72 ||
            (b[21] > 1 && out->methods[1].args[0].vt == 72))) {
        if (out->methods[0].args[0].vt != 72) return 0;
        if (b[21] != 1) {
            if (b[21] != 3 || out->methods[1].args[0].vt != 72) return 0;
            const WxeMethod *revoke = &out->methods[2];
            if (revoke->invoke != 1 || revoke->count != 1 ||
                revoke->args[0].vt != 3 || revoke->args[0].flags != 1) return 0;
        }
    }
    // WXL2 stores a nonzero IID for each typed result after the methods.
    // The total length check above bounds the tail within the unused slots.
    unsigned char *tail = (unsigned char *)&out->methods + sizeof(WxeMethod) * b[21];
    for (unsigned i = 0; i < typed; ++i) {
        nonzero = 0;
        for (unsigned j = 0; j < 16; ++j) {
            unsigned k = 16 * i + j;
            nonzero |= (tail[k] = b[24 + 40 * b[21] + k]);
        }
        if (!nonzero) return 0;
    }
    // Preserve the distinction when a validated shape is copied.
    out->reserved[0] = (unsigned char)local;
    out->reserved[1] = (unsigned char)typed;
    out->slots = b[20];
    out->count = b[21];
    return 1;
}

static inline int wxe_abi_decode(WxeInterface *out, const void *iid,
                                 const void *data, unsigned len) {
    return wxe_abi_decode_for(out, iid, data, len, 0);
}

static inline int wxe_abi_decode_local(WxeInterface *out, const void *iid,
                                       const void *data, unsigned len) {
    return wxe_abi_decode_for(out, iid, data, len, 1);
}

static inline const WxeMethod *wxe_abi_method_for(const WxeInterface *iface, unsigned slot,
                                                  int local) {
    unsigned first = wxe_abi_first_slot(iface);
    if (!first || iface->reserved[0] != local || (!local && iface->reserved[1]) ||
        slot < first || slot >= iface->slots) return 0;
    const WxeMethod *m = &iface->methods[slot - first];
    return m->slot == slot && wxe_abi_method_valid_for(m, local) ? m : 0;
}

static inline const WxeMethod *wxe_abi_method(const WxeInterface *iface, unsigned slot) {
    return wxe_abi_method_for(iface, slot, 0);
}

static inline const WxeMethod *wxe_abi_method_local(const WxeInterface *iface, unsigned slot) {
    return wxe_abi_method_for(iface, slot, 1);
}
static inline const unsigned char *wxe_abi_result_iid(const WxeInterface *iface, unsigned slot) {
    const WxeMethod *m = wxe_abi_method_local(iface, slot);
    if (!m || !wxe_abi_typed_result(m)) return 0;
    unsigned index = 0;
    for (const WxeMethod *p = iface->methods; p < m; ++p)
        index += wxe_abi_typed_result(p);
    unsigned offset = sizeof(WxeMethod) * iface->count + 16 * index;
    if (index >= iface->reserved[1] || offset + 16 > sizeof(iface->methods)) return 0;
    return (const unsigned char *)&iface->methods + offset;
}
#endif
