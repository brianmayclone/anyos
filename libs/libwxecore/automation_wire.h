// SPDX-License-Identifier: MIT
// Automation request and response payloads. The broker supplies its own
// length prefix. No addresses, including BSTR and [out] pointers, cross it.
// All integers are little endian. Each side must supply its local signature.
#pragma once
#include <stdint.h>
#include "automation_abi.h"

#ifndef WXE_WIRE_ALLOC
#define WXE_WIRE_ALLOC SysAllocStringByteLen
#endif
#ifndef WXE_WIRE_FREE
#define WXE_WIRE_FREE SysFreeString
#endif
#ifndef WXE_WIRE_BYTES
#define WXE_WIRE_BYTES SysStringByteLen
#endif

#define WXE_WIRE_MAX 16384
#define WXE_WIRE_INVALID 0x80070057u
#define WXE_WIRE_SHORT 0x8007007au
#define WXE_WIRE_MEMORY 0x8007000eu
#define WXE_WIRE_POINTER 0x80004003u
#define WXE_WIRE_TYPE 0x80020005u

// On the server, pass args (excluding this) directly to the method. Output
// arguments point inside this structure, which must stay at the same address
// until wxe_wire_free. It owns both decoded input and returned output BSTRs.
typedef struct {
    // Only the local call frame is pointer-sized. HRESULT, lengths,
    // VT_I4 and the null interface marker remain 32-bit on the wire.
    uintptr_t args[8];
    uintptr_t values[8];
    uint32_t strings;
} WxeDecodedArgs;

static void wxe_wire_free(WxeDecodedArgs *decoded) {
    for (unsigned i = 0; i < 8; ++i) {
        if (!(decoded->strings & (1u << i))) continue;
        uintptr_t value = decoded->values[i];
        if (!value) continue;
        // A server might return the same allocation in multiple slots.
        for (unsigned j = i + 1; j < 8; ++j)
            if ((decoded->strings & (1u << j)) && decoded->values[j] == value)
                decoded->values[j] = 0;
        WXE_WIRE_FREE((uint16_t *)value);
    }
    *decoded = (WxeDecodedArgs){0};
}

static unsigned wxe_wire_width(unsigned vt) {
    if (vt == 16 || vt == 17) return 1; // I1, UI1
    if (vt == 2 || vt == 11 || vt == 18) return 2; // I2, VARIANT_BOOL, UI2
    return 4;
}

// The vtable proxy is still PE32-only. The server may be PE32 or PE64.
#if UINTPTR_MAX == UINT32_MAX
static uint32_t wxe_wire_check_args(const WxeMethod *m, const uint32_t *args) {
    if (!wxe_abi_valid_method(m)) return WXE_WIRE_INVALID;
    if (m->count && !args) return WXE_WIRE_POINTER;
    for (unsigned i = 0; i < m->count; ++i) {
        if (!(m->args[i].flags & 2)) continue;
        if (!args[i]) return WXE_WIRE_POINTER;
        // Overlapping output cells have ambiguous ownership on unmarshalling.
        for (unsigned j = 0; j < i; ++j) {
            if (!(m->args[j].flags & 2)) continue;
            uint32_t a = args[i], b = args[j];
            if (a <= b ? b - a < wxe_wire_width(m->args[i].vt)
                       : a - b < wxe_wire_width(m->args[j].vt))
                return WXE_WIRE_INVALID;
        }
    }
    return 0;
}

#endif

static void wxe_wire_put(uint8_t *p, uint32_t value, unsigned n) {
    for (unsigned i = 0; i < n; ++i) p[i] = (uint8_t)(value >> (8 * i));
}
static uint32_t wxe_wire_get(const uint8_t *p, unsigned n) {
    uint32_t value = 0;
    for (unsigned i = 0; i < n; ++i) value |= (uint32_t)p[i] << (8 * i);
    return value;
}

// Header is slot, invocation kind, argument count, direction and DISPID,
// followed by the complete signature and (for replies) the method HRESULT.
static unsigned wxe_wire_header(const WxeMethod *m, unsigned reply, uint8_t *p) {
    p[0] = m->slot;
    p[1] = m->invoke;
    p[2] = m->count;
    p[3] = reply ? 2 : 1;
    wxe_wire_put(p + 4, (uint32_t)m->dispid, 4);
    for (unsigned i = 0; i < m->count; ++i) {
        p[8 + 3*i] = m->args[i].vt;
        p[9 + 3*i] = m->args[i].flags;
        p[10 + 3*i] = m->args[i].pointers;
    }
    return 8 + 3*m->count;
}

static uint32_t wxe_wire_encode(const WxeMethod *m, const uintptr_t *values,
                                unsigned reply, uint32_t hr, uint8_t *buf, uint32_t *len) {
    if (!buf || !len) return WXE_WIRE_POINTER;
    uint32_t limit = *len < WXE_WIRE_MAX ? *len : WXE_WIRE_MAX;
    *len = 0;
    if (!wxe_abi_valid_method(m)) return WXE_WIRE_INVALID;
    if (limit < 8u + 3u*m->count + 4u*reply) return WXE_WIRE_SHORT;
    unsigned pos = wxe_wire_header(m, reply, buf);
    if (reply) {
        wxe_wire_put(buf + pos, hr, 4);
        pos += 4;
    }
    // A failed call does not initialize its outputs.
    for (unsigned i = 0; i < m->count && !(hr >> 31); ++i) {
        const WxeParam *p = &m->args[i];
        if (!(p->flags & (reply ? 2 : 1))) continue;
        uintptr_t value = values[i];
        // Requests carry the caller's initial LONG. Replies already contain
        // the updated value in the server's private output cell.
        if (!reply && p->vt == 3 && p->flags == 3)
            value = wxe_wire_get((const uint8_t *)value, 4);
        if (p->vt == 29 && value) return WXE_WIRE_TYPE;
        unsigned n = wxe_wire_width(p->vt);
        if (limit - pos < n) return WXE_WIRE_SHORT;
        if (p->vt == 8) {
            const uint16_t *s = (const uint16_t *)value;
            uint32_t bytes = s ? WXE_WIRE_BYTES(s) : UINT32_MAX;
            if (s && bytes > limit - pos - 4) return WXE_WIRE_SHORT;
            wxe_wire_put(buf + pos, bytes, 4);
            pos += 4;
            if (s)
                for (uint32_t j = 0; j < bytes; ++j) buf[pos++] = ((const uint8_t *)s)[j];
        } else {
            wxe_wire_put(buf + pos, (uint32_t)value, n);
            pos += n;
        }
    }
    *len = pos;
    return 0;
}

static uint32_t wxe_wire_decode(const WxeMethod *m, const uint8_t *buf, uint32_t len,
                                WxeDecodedArgs *d, uint32_t *reply_hr) {
    if (!d) return WXE_WIRE_POINTER;
    *d = (WxeDecodedArgs){0};
    if (!buf || len > WXE_WIRE_MAX || !wxe_abi_valid_method(m)) return WXE_WIRE_INVALID;
    uint8_t expected[8 + 3*8];
    unsigned pos = wxe_wire_header(m, reply_hr != 0, expected);
    if (len < pos) return WXE_WIRE_INVALID;
    for (unsigned j = 0; j < pos; ++j)
        if (buf[j] != expected[j]) return WXE_WIRE_TYPE;
    uint32_t hr = 0, status = WXE_WIRE_INVALID;
    if (reply_hr) {
        if (len - pos < 4) return WXE_WIRE_INVALID;
        hr = wxe_wire_get(buf + pos, 4);
        pos += 4;
    }
    for (unsigned i = 0; i < m->count && !(hr >> 31); ++i) {
        const WxeParam *p = &m->args[i];
        if (p->vt == 8) d->strings |= 1u << i;
        if (p->flags & 2) d->args[i] = (uintptr_t)&d->values[i];
        if (!(p->flags & (reply_hr ? 2 : 1))) continue;
        unsigned n = wxe_wire_width(p->vt);
        if (len - pos < n) goto fail;
        uintptr_t value = wxe_wire_get(buf + pos, n);
        pos += n;
        if (p->vt == 8) {
            uint32_t bytes = (uint32_t)value;
            value = 0;
            if (bytes != UINT32_MAX) {
                if (bytes > len - pos) goto fail;
                value = (uintptr_t)WXE_WIRE_ALLOC((const char *)buf + pos, bytes);
                if (!value) {
                    status = WXE_WIRE_MEMORY;
                    goto fail;
                }
                pos += bytes;
            }
        } else if (p->vt == 29 && value) {
            status = WXE_WIRE_TYPE;
            goto fail;
        } else if (p->vt == 16) {
            value = (uint32_t)(int8_t)value;
        } else if (p->vt == 2 || p->vt == 11) {
            value = (uint32_t)(int16_t)value;
        }
        d->values[i] = value;
        if (!(p->flags & 2)) d->args[i] = value;
    }
    if (pos != len) goto fail;
    if (reply_hr) *reply_hr = hr;
    return 0;
fail:
    wxe_wire_free(d);
    return status;
}

#if UINTPTR_MAX == UINT32_MAX
static uint32_t wxe_wire_encode_request(const WxeMethod *m, const uint32_t *args,
                                        uint8_t *buf, uint32_t *len) {
    uint32_t status = wxe_wire_check_args(m, args);
    if (status) return status;
    return wxe_wire_encode(m, args, 0, 0, buf, len);
}
#endif

static uint32_t wxe_wire_decode_request(const WxeMethod *m, const uint8_t *buf,
                                        uint32_t len, WxeDecodedArgs *d) {
    return wxe_wire_decode(m, buf, len, d, 0);
}
static uint32_t wxe_wire_encode_reply(const WxeMethod *m, const WxeDecodedArgs *d,
                                      uint32_t hr, uint8_t *buf, uint32_t *len) {
    if (!d) return WXE_WIRE_POINTER;
    return wxe_wire_encode(m, d->values, 1, hr, buf, len);
}
#if UINTPTR_MAX == UINT32_MAX
static uint32_t wxe_wire_decode_reply(const WxeMethod *m, const uint8_t *buf,
                                      uint32_t len, const uint32_t *args, uint32_t *hr) {
    if (!hr) return WXE_WIRE_POINTER;
    uint32_t status = wxe_wire_check_args(m, args);
    if (status) return status;
    WxeDecodedArgs d;
    status = wxe_wire_decode(m, buf, len, &d, hr);
    if (status) return status;
    // Commit only after the whole packet has been checked and allocated.
    if (!(*hr >> 31)) {
        for (unsigned i = 0; i < m->count; ++i) {
            if (!(m->args[i].flags & 2)) continue;
            wxe_wire_put((uint8_t *)args[i], d.values[i], wxe_wire_width(m->args[i].vt));
            d.strings &= ~(1u << i);
        }
    }
    wxe_wire_free(&d);
    return 0;
}
#endif
