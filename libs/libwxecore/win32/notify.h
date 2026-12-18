// SPDX-License-Identifier: MIT
// SHELL32 notification area icons. Resolve HICON and ANSI data inside
// the PE. The host receives one fixed-size packet without guest pointers.
#pragma once

typedef struct {
    u32 size;
    uintptr_t window;
    u32 id, flags, callback;
    uintptr_t icon;
} NotifyHead;

#define NOTIFY_DATA(T) struct { \
    NotifyHead head; \
    T tip[128]; \
    u32 state, mask; \
    T info[256]; \
    u32 version; \
    T title[64]; \
    u32 info_flags, guid[4]; \
    uintptr_t balloon; \
}
typedef NOTIFY_DATA(char) NotifyA;
typedef NOTIFY_DATA(u16) NotifyW;
#undef NOTIFY_DATA
_Static_assert(sizeof(NotifyA) == (sizeof(uintptr_t) == 4 ? 508 : 528), "NOTIFYICONDATAA");
_Static_assert(sizeof(NotifyW) == (sizeof(uintptr_t) == 4 ? 956 : 976), "NOTIFYICONDATAW");

typedef struct {
    u32 id, flags, callback, state, mask, version, guid[4];
    u32 image[256];
    u16 tip[128], title[64], info[256];
} TrayPacket;
_Static_assert(sizeof(TrayPacket) == 1960, "tray packet");

#ifndef _M_IX86
DISPATCH_IMPORT int WxeNotifyIcon(uintptr_t, u32, const TrayPacket *);
#endif

// Fit into the native 16x16 tile. Average premultiplied samples and
// convert back to the compositor's straight ARGB representation.
static int tray_image(u32 *out, uintptr_t handle) {
    Icon *i = acquire(handle);
    if (!i)
        return 0;
    u32 max = i->width > i->height ? i->width : i->height;
    u32 w = (16 * i->width + max - 1) / max, h = (16 * i->height + max - 1) / max;
    for (u32 y = 0; y < h; ++y) {
        for (u32 x = 0; x < w; ++x) {
            u32 a = 0, r = 0, g = 0, b = 0, n = 0;
            u32 sy = y * i->height / h, sx = x * i->width / w;
            u32 ey = ((y + 1) * i->height + h - 1) / h, ex = ((x + 1) * i->width + w - 1) / w;
            for (u32 row = sy; row < ey; ++row) {
                for (u32 col = sx; col < ex; ++col) {
                    u32 v = i->pixels[row * i->width + col];
                    u32 alpha = v >> 24;
                    a += alpha;
                    r += (v >> 16 & 255) * alpha;
                    g += (v >> 8 & 255) * alpha;
                    b += (v & 255) * alpha;
                    ++n;
                }
            }
            if (a)
                out[(y + (16 - h) / 2) * 16 + x + (16 - w) / 2] =
                    ((a + n / 2) / n << 24) | (r / a << 16) | (g / a << 8) | b / a;
        }
    }
    release(i);
    return 1;
}

static int tray_text(u16 *out, const void *input, int limit, int wide) {
    if (wide) {
        const u16 *s = input;
        for (int i = 0; i < limit && s[i]; ++i)
            out[i] = s[i];
        return 1;
    }
    const char *s = input;
    int n = 0;
    while (n < limit && s[n])
        ++n;
    return !n || MultiByteToWideChar(0, 0, s, n, out, limit) > 0;
}

static int notify_icon(u32 op, const NotifyHead *in, int wide) {
    if (!in)
        goto invalid;
    if (op > 4 || op == 3)
        goto unsupported;
    u32 v1 = sizeof(NotifyHead) + (wide ? 128 : 64);
    u32 v2 = wide ? offsetof(NotifyW, guid) : offsetof(NotifyA, guid);
    u32 v3 = wide ? offsetof(NotifyW, balloon) : offsetof(NotifyA, balloon);
    u32 full = wide ? sizeof(NotifyW) : sizeof(NotifyA);
    u32 size = in->size;
    if (size != v1 && size != v2 && size != v3 && size != full)
        goto invalid;
    if (!in->window)
        goto invalid;
    TrayPacket p = {0};
    p.id = in->id;
    p.flags = in->flags;
    if (op == 2 || op == 4)
        p.flags &= 32; // DELETE and SETVERSION only use the identity.
    if (p.flags & ~255u)
        goto unsupported;
    if ((size == v1 && ((p.flags & ~7u) || op == 4)) || ((p.flags & 32) && size < v3))
        goto invalid;
    const NotifyA *a = (const NotifyA *)in;
    const NotifyW *w = (const NotifyW *)in;
    if (p.flags & 1)
        p.callback = in->callback;
    if ((p.flags & 2) && !tray_image(p.image, in->icon))
        return 0;
    if ((p.flags & 4) && !tray_text(p.tip, (const u8 *)in + sizeof *in, size == v1 ? 64 : 128, wide))
        return 0;
    if (p.flags & 8) {
        p.state = wide ? w->state : a->state;
        p.mask = wide ? w->mask : a->mask;
        if (p.mask & ~1u)
            goto unsupported;
    }
    if (p.flags & 16) {
        if (!tray_text(p.title, wide ? (const void *)w->title : (const void *)a->title, 64, wide) ||
            !tray_text(p.info, wide ? (const void *)w->info : (const void *)a->info, 256, wide))
            return 0;
    }
    if (p.flags & 32)
        __builtin_memcpy(p.guid, (const u8 *)in + v2, sizeof p.guid);
    if (op == 4)
        p.version = wide ? w->version : a->version;
#ifdef _M_IX86
    return wxe_call(0x153, in->window, op, U(&p), 0);
#else
    return WxeNotifyIcon(in->window, op, &p);
#endif
invalid:
    SetLastError(87);
    return 0;
unsupported:
    SetLastError(50);
    return 0;
}

int WIN(Shell_NotifyIconW, 8) Shell_NotifyIconW(u32 op, const NotifyW *data) {
    return notify_icon(op, (const NotifyHead *)data, 1);
}
int WIN(Shell_NotifyIconA, 8) Shell_NotifyIconA(u32 op, const NotifyA *data) {
    return notify_icon(op, (const NotifyHead *)data, 0);
}
