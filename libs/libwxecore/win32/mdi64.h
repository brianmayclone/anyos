// SPDX-License-Identifier: MIT
// Multiple document interface for PE32+. The client is a registered child
// class. Its document windows are ordinary children, so painting, input and
// clipping need no special case.
DISPATCH_IMPORT int ScreenToClient(uintptr_t, void *);
typedef struct {
    const void *cls, *title;
    uintptr_t owner;
    int x, y, cx, cy;
    u32 style;
    uintptr_t lparam;
} MdiCreate64;
_Static_assert(sizeof(MdiCreate64) == 56, "MDICREATESTRUCT");
typedef struct {
    uintptr_t active, menu;
    u32 first, cascade;
} MdiClient;
enum { MDI_CREATE = 0x220, MDI_DESTROY, MDI_ACTIVATE, MDI_RESTORE, MDI_NEXT, MDI_MAXIMIZE,
       MDI_TILE, MDI_CASCADE, MDI_ARRANGE, MDI_GETACTIVE, MDI_SETMENU = 0x230, MDI_REFRESH = 0x234 };
#define MDI_CHILD_STYLE 0x40u       // WS_EX_MDICHILD
#define MDI_MAXIMIZED 0x01000000u   // WS_MAXIMIZE

static uintptr_t mdi_client_proc(uintptr_t, u32, uintptr_t, uintptr_t);

static MdiClient *mdi_client(uintptr_t h) {
    enter();
    Window64 *b = h ? binding(h) : NULL;
    MdiClient *c = NULL;
    if (b && b->proc && b->tid == me() && b->size >= sizeof c && b->extra &&
        WxeWindowClassAtom(h, 1) == __atomic_load_n(&mdi_atom, __ATOMIC_ACQUIRE))
        __builtin_memcpy(&c, b->extra, sizeof c);
    leave();
    return c;
}

// Document windows in creation order. A callback may destroy any of them,
// so callers look a handle up again after every message.
static unsigned mdi_children(uintptr_t client, uintptr_t *out, unsigned capacity) {
    struct { u32 serial; uintptr_t h; } next = {0, 0};
    unsigned n = 0;
    enter();
    for (u32 last = 0; n < capacity; last = next.serial) {
        next.h = 0;
        for (unsigned i = 0; i < WINDOWS; ++i) {
            Window64 *b = &bindings[i];
            if (b->h && b->proc && b->parent == client && (b->extended & MDI_CHILD_STYLE) &&
                b->serial > last && (!next.h || b->serial < next.serial)) {
                next.h = b->h;
                next.serial = b->serial;
            }
        }
        if (!next.h) break;
        out[n++] = next.h;
    }
    leave();
    return n;
}
static int mdi_owns(uintptr_t client, uintptr_t child) {
    enter();
    Window64 *b = child ? binding(child) : NULL;
    int ok = b && b->proc && b->parent == client && (b->extended & MDI_CHILD_STYLE) &&
        !b->destroying.length;
    leave();
    return ok;
}
static uintptr_t mdi_next(uintptr_t client, uintptr_t from, int back) {
    uintptr_t items[WINDOWS];
    unsigned n = mdi_children(client, items, WINDOWS), at = n;
    for (unsigned i = 0; i < n; ++i) if (items[i] == from) at = i;
    for (unsigned step = 1; step <= n; ++step) {
        uintptr_t h = items[at == n ? step - 1 : (at + (back ? n - step : step)) % n];
        if (h != from && mdi_owns(client, h) && IsWindowVisible(h) && IsWindowEnabled(h)) return h;
    }
    return 0;
}

static int mdi_zoom(uintptr_t client, uintptr_t child, int maximize) {
    int r[4], area[4];
    if (!mdi_owns(client, child) || !GetClientRect(client, area) || !GetWindowRect(child, r)) return 0;
    if (!ScreenToClient(client, r) || !ScreenToClient(client, r + 2)) return 0;
    enter();
    Window64 *b = binding(child);
    int zoomed = b && (b->style & MDI_MAXIMIZED);
    if (!b || (!maximize && !zoomed)) {
        leave();
        return b != NULL;
    }
    if (maximize) {
        if (!zoomed) __builtin_memcpy(b->popup_restore, r, sizeof r);
        b->style |= MDI_MAXIMIZED;
        __builtin_memcpy(r, area, sizeof r);
    } else {
        b->style &= ~MDI_MAXIMIZED;
        __builtin_memcpy(r, b->popup_restore, sizeof r);
    }
    leave();
    // The style bit makes DefWindowProc report SIZE_MAXIMIZED for this move.
    return SetWindowPos(child, 0, r[0], r[1], r[2] - r[0], r[3] - r[1], 0x14);
}

static void mdi_activate(uintptr_t client, uintptr_t child) {
    MdiClient *c = mdi_client(client);
    if (!c || c->active == child) return;
    uintptr_t old = mdi_owns(client, c->active) ? c->active : 0;
    int zoomed = old && IsZoomed(old);
    if (old) {
        if (!SendMessageW(old, 0x86, 0, child)) return; // WM_NCACTIVATE
        SendMessageW(old, MDI_ACTIVATE, old, child);
        if (!(c = mdi_client(client))) return;
    }
    c->active = child;
    if (!mdi_owns(client, child)) {
        c->active = 0;
        return;
    }
    if (zoomed) {
        mdi_zoom(client, old, 0);
        mdi_zoom(client, child, 1);
    }
    SetWindowPos(child, 0, 0, 0, 0, 0, 0x13); // top, no size, move or activation
    SendMessageW(child, 0x86, 1, old);
    SendMessageW(child, MDI_ACTIVATE, old, child);
    uintptr_t focus = GetFocus();
    if (mdi_owns(client, child) && (focus == client || (old && (focus == old || IsChild(old, focus)))))
        SetFocus(child);
}

static uintptr_t mdi_create(uintptr_t client, u32 ex, uintptr_t cls, const void *title, u32 style,
                            int x, int y, int w, int height, uintptr_t module, void *parameter, int wide) {
    MdiClient *c = mdi_client(client);
    int area[4];
    if (!c || !GetClientRect(client, area)) return fail(1406); // ERROR_TLW_WITH_WSCHILD
    style |= 0x44000000; // WS_CHILD | WS_CLIPSIBLINGS
    if (!(GetWindowLongW(client, -16) & 1)) // MDIS_ALLCHILDSTYLES
        style |= 0x12cf0000; // WS_VISIBLE | WS_CLIPCHILDREN | WS_OVERLAPPEDWINDOW
    int step = GetSystemMetrics(4) + GetSystemMetrics(33);
    if (x == INT32_MIN || y == INT32_MIN) x = y = (int)(c->cascade++ % 8) * step;
    if (w == INT32_MIN || w == 0) w = area[2] * 3 / 4;
    if (height == INT32_MIN || height == 0) height = area[3] * 3 / 4;
    uintptr_t before[WINDOWS];
    u32 id = c->first + mdi_children(client, before, WINDOWS);
    uintptr_t previous = mdi_owns(client, c->active) ? c->active : 0;
    int zoomed = (style & MDI_MAXIMIZED) || (previous && IsZoomed(previous));
    MdiCreate64 info = {(const void *)cls, title, module, x, y, w, height, style, (uintptr_t)parameter};
    ex |= MDI_CHILD_STYLE;
    style &= ~MDI_MAXIMIZED;
    uintptr_t h = wide
        ? WxeCreateWindowExW(ex, cls, title, style, x, y, w, height, client, id, module, &info)
        : WxeCreateWindowExA(ex, cls, title, style, x, y, w, height, client, id, module, &info);
    if (!h || !mdi_owns(client, h)) return h;
    if (style & 0x10000000) {
        mdi_activate(client, h);
        if (zoomed) mdi_zoom(client, h, 1);
    }
    return mdi_owns(client, h) ? h : 0;
}

static void mdi_arrange(uintptr_t client, u32 how, int cascade) {
    uintptr_t items[WINDOWS];
    int area[4];
    unsigned n = mdi_children(client, items, WINDOWS), count = 0;
    if (!GetClientRect(client, area)) return;
    for (unsigned i = 0; i < n; ++i)
        if (mdi_owns(client, items[i]) && IsWindowVisible(items[i])) items[count++] = items[i];
    if (!count) return;
    int step = GetSystemMetrics(4) + GetSystemMetrics(33);
    unsigned columns = 1;
    if (!cascade && !(how & 1)) while ((columns + 1) * (columns + 1) <= count) ++columns;
    unsigned rows = (count + columns - 1) / columns;
    if (!cascade && !(how & 1)) { unsigned t = rows; rows = columns; columns = t; } // MDITILE_VERTICAL
    for (unsigned i = 0; i < count; ++i) {
        if (IsZoomed(items[i])) mdi_zoom(client, items[i], 0);
        int w = cascade ? area[2] * 3 / 4 : area[2] / (int)columns;
        int height = cascade ? area[3] * 3 / 4 : area[3] / (int)rows;
        int x = cascade ? (int)(i % 8) * step : (int)(i % columns) * w;
        int y = cascade ? (int)(i % 8) * step : (int)(i / columns) * height;
        SetWindowPos(items[i], 0, x, y, w, height, 0x14);
    }
}

static uintptr_t mdi_client_proc(uintptr_t h, u32 m, uintptr_t w, uintptr_t l) {
    MdiClient *c = mdi_client(h);
    if (m == 1) { // CREATESTRUCT.lpCreateParams is a CLIENTCREATESTRUCT
        const uintptr_t *create = *(const uintptr_t *const *)l;
        if (!(c = malloc(sizeof *c))) return UINTPTR_MAX;
        *c = (MdiClient){.menu = create ? create[0] : 0, .first = create ? (u32)create[1] : 0};
        SetWindowLongPtrW(h, 0, (uintptr_t)c);
        return 0;
    }
    if (!c) return DefWindowProcW(h, m, w, l);
    uintptr_t active = mdi_owns(h, c->active) ? c->active : 0;
    switch (m) {
    case 0x82:
        SetWindowLongPtrW(h, 0, 0);
        free(c);
        return 0;
    case 5:
        if (active && IsZoomed(active)) mdi_zoom(h, active, 1);
        return 0;
    case 7:
        if (active) SetFocus(active);
        return 0;
    case 0x86:
        if (active) SendMessageW(active, m, w, l);
        return 1;
    case MDI_CREATE: { // with MDIS_ALLCHILDSTYLES a document may start hidden, frameworks show it later
        const MdiCreate64 *i = (const MdiCreate64 *)l;
        return i ? mdi_create(h, 0, (uintptr_t)i->cls, i->title, i->style, i->x, i->y,
                              i->cx, i->cy, i->owner, (void *)i->lparam, 1) : 0;
    }
    case MDI_DESTROY:
        if (!mdi_owns(h, w)) return 0;
        if (w == active) {
            uintptr_t next = mdi_next(h, w, 0);
            if (next) mdi_activate(h, next);
            else {
                SendMessageW(w, MDI_ACTIVATE, w, 0);
                if ((c = mdi_client(h))) c->active = 0;
            }
        }
        if (mdi_owns(h, w)) DestroyWindow(w);
        return 0;
    case MDI_ACTIVATE:
        if (mdi_owns(h, w)) mdi_activate(h, w);
        return 0;
    case MDI_NEXT: {
        uintptr_t next = mdi_next(h, mdi_owns(h, w) ? w : active, l != 0);
        if (next) mdi_activate(h, next);
        return 0;
    }
    case MDI_MAXIMIZE:
    case MDI_RESTORE:
        // Both also show a document that is still hidden.
        if (mdi_owns(h, w)) {
            mdi_activate(h, w);
            ShowWindow(w, m == MDI_MAXIMIZE ? 3 : 9);
        }
        return 0;
    case MDI_TILE:
    case MDI_CASCADE:
        mdi_arrange(h, (u32)w, m == MDI_CASCADE);
        return 1;
    case MDI_ARRANGE:
    case MDI_REFRESH:
        return 0;
    case MDI_GETACTIVE:
        // A document can end through DestroyWindow without WM_MDIDESTROY.
        if (!active) active = c->active = mdi_next(h, 0, 0);
        if (l) *(int *)l = active && IsZoomed(active);
        return active;
    case MDI_SETMENU: {
        uintptr_t frame = GetParent(h), old = GetMenu(frame);
        if (l) c->menu = l;
        if (w) SetMenu(frame, w);
        return old;
    }
    }
    return DefWindowProcW(h, m, w, l);
}

static int register_mdi(void) {
    static u32 guard;
    while (__atomic_exchange_n(&guard, 1, __ATOMIC_ACQUIRE)) __builtin_ia32_pause();
    if (!mdi_atom) {
        // CS_GLOBALCLASS: every module of the process names this class.
        uintptr_t wc[10] = {80 | 0x4000ull << 32, (uintptr_t)mdi_client_proc, 8ull << 32, 0, 0, 0, 13, 0, // COLOR_APPWORKSPACE
                            (uintptr_t)L"MDICLIENT", 0};
        __atomic_store_n(&mdi_atom, RegisterClassExW(wc), __ATOMIC_RELEASE);
    }
    __atomic_store_n(&guard, 0, __ATOMIC_RELEASE);
    return mdi_atom != 0;
}

// ShowWindow on a document window. Returns zero when the caller goes on.
static int mdi_show(uintptr_t h, int mode) {
    if (mode != 1 && mode != 3 && mode != 9) return 0;
    uintptr_t client = GetParent(h);
    if (!mdi_client(client) || !mdi_owns(client, h)) return 0;
    if (mode == 3) mdi_activate(client, h);
    return mdi_zoom(client, h, mode == 3);
}

uintptr_t WIN(DefFrameProcW, 20)
DefFrameProcW(uintptr_t h, uintptr_t client, u32 m, uintptr_t w, uintptr_t l) {
    MdiClient *c = mdi_client(client);
    if (c) switch (m) {
    case 5: // WM_SIZE
        if (w != 1) MoveWindow(client, 0, 0, (u16)l, (u16)(l >> 16), 1);
        break;
    case 7:
        SetFocus(client);
        return 0;
    case 0x86:
        SendMessageW(client, m, w, l);
        break;
    case 0x111: {
        uintptr_t items[WINDOWS];
        unsigned n = mdi_children(client, items, WINDOWS);
        u32 id = (u16)w;
        if (id >= 0xf000) {
            uintptr_t active = SendMessageW(client, MDI_GETACTIVE, 0, 0);
            if (active && IsZoomed(active)) return SendMessageW(active, 0x112, w, l);
        } else if (c->first && id >= c->first && id - c->first < n) {
            SendMessageW(client, MDI_ACTIVATE, items[id - c->first], 0);
            return 0;
        }
        break;
    }
    }
    return DefWindowProcW(h, m, w, l);
}
uintptr_t WIN(DefFrameProcA, 20)
DefFrameProcA(uintptr_t h, uintptr_t client, u32 m, uintptr_t w, uintptr_t l) {
    return DefFrameProcW(h, client, m, w, l);
}

uintptr_t WIN(DefMDIChildProcW, 16) DefMDIChildProcW(uintptr_t h, u32 m, uintptr_t w, uintptr_t l) {
    uintptr_t client = GetParent(h);
    if (!mdi_client(client)) return DefWindowProcW(h, m, w, l);
    switch (m) {
    case 7: // WM_SETFOCUS
    case 0x22: // WM_CHILDACTIVATE
        mdi_activate(client, h);
        break;
    case 0x10:
        SendMessageW(client, MDI_DESTROY, h, 0);
        return 0;
    case 0x24: { // WM_GETMINMAXINFO: a document fills at most its client
        int area[4], *info = (int *)l;
        if (info && GetClientRect(client, area)) {
            info[2] = area[2], info[3] = area[3];
            info[4] = info[5] = 0;
        }
        return 0;
    }
    case 0x86:
        return 1;
    case 0x112:
        switch (w & 0xfff0) {
        case 0xf030: SendMessageW(client, MDI_MAXIMIZE, h, 0); return 0;
        case 0xf120: SendMessageW(client, MDI_RESTORE, h, 0); return 0;
        case 0xf040: SendMessageW(client, MDI_NEXT, h, 0); return 0;
        case 0xf050: SendMessageW(client, MDI_NEXT, h, 1); return 0;
        case 0xf060: SendMessageW(h, 0x10, 0, 0); return 0;
        }
    }
    return DefWindowProcW(h, m, w, l);
}
uintptr_t WIN(DefMDIChildProcA, 16) DefMDIChildProcA(uintptr_t h, u32 m, uintptr_t w, uintptr_t l) {
    return DefMDIChildProcW(h, m, w, l);
}

uintptr_t WIN(CreateMDIWindowW, 40)
CreateMDIWindowW(const u16 *cls, const u16 *title, u32 style, int x, int y, int w, int height,
                 uintptr_t client, uintptr_t module, uintptr_t parameter) {
    return CreateWindowExW(MDI_CHILD_STYLE, (uintptr_t)cls, title, style, x, y, w, height, client, 0,
                           module, (void *)parameter);
}
uintptr_t WIN(CreateMDIWindowA, 40)
CreateMDIWindowA(const char *cls, const char *title, u32 style, int x, int y, int w, int height,
                 uintptr_t client, uintptr_t module, uintptr_t parameter) {
    return CreateWindowExA(MDI_CHILD_STYLE, (uintptr_t)cls, title, style, x, y, w, height, client, 0,
                           module, (void *)parameter);
}

int WIN(TranslateMDISysAccel, 8) TranslateMDISysAccel(uintptr_t client, const WinMessage *msg) {
    if (!msg || !mdi_client(client) || (msg->msg != 0x100 && msg->msg != 0x104) || !(GetKeyState(17) & 0x8000))
        return 0;
    uintptr_t active = SendMessageW(client, MDI_GETACTIVE, 0, 0);
    int shift = (GetKeyState(16) & 0x8000) != 0;
    u32 command = msg->w == 0x73 && !shift ? 0xf060          // Ctrl+F4
        : msg->w == 0x75 || msg->w == 9 ? (shift ? 0xf050 : 0xf040) : 0; // Ctrl+F6, Ctrl+Tab
    if (!active || !command) return 0;
    SendMessageW(active, 0x112, command, msg->w);
    return 1;
}
