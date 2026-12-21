// SPDX-License-Identifier: MIT
// One-row Win64 image toolbar. The application owns the image lists.
// TBBUTTON pointers and callbacks never cross the process boundary.
typedef struct {
    int image, command;
    unsigned char state, style, reserved[6];
    uintptr_t data, string;
} ToolbarButton;
_Static_assert(sizeof(ToolbarButton) == 32, "Win64 TBBUTTON");
typedef struct {
    int count, width, height, pressed;
    uintptr_t lists[3], owned_list;
    ToolbarButton buttons[512];
} Toolbar;
void wxe_toolbar_icon(uintptr_t, int, u32 *, int, int, int, int, int, int, int);

uintptr_t ImageList_Create(int, int, u32, int, int);
int ImageList_Destroy(uintptr_t);
int ImageList_AddMasked(uintptr_t, uintptr_t, u32);
uintptr_t LoadBitmapW(uintptr_t, const u16 *);

static int toolbar_span(Toolbar *t, ToolbarButton *b) {
    if (b->state & 8) // TBSTATE_HIDDEN
        return 0;
    if (b->style & 1) // BTNS_SEP
        return b->image > 0 && b->image <= 1024 ? b->image : 8;
    return t->width;
}
static int toolbar_index(Toolbar *t, int command) {
    for (int i = 0; i < t->count; ++i)
        if (t->buttons[i].command == command)
            return i;
    return -1;
}
static int toolbar_offset(Toolbar *t, int n) {
    int x = 0;
    for (int i = 0; i < n; ++i)
        x += toolbar_span(t, &t->buttons[i]);
    return x;
}
static int toolbar_hit(Toolbar *t, int x, int y) {
    if (x < 0 || y < 0 || y >= t->height)
        return -1;
    for (int i = 0; i < t->count; ++i)
        if ((x -= toolbar_span(t, &t->buttons[i])) < 0)
            return t->buttons[i].style & 1 ? -1 : i;
    return -1;
}
static void toolbar_paint(uintptr_t h, Toolbar *t) {
    int r[4];
    if (!GetClientRect(h, r) || r[2] <= 0 || r[3] <= 0 || r[2] > 1048576 / r[3])
        return;
    int width = r[2], height = r[3];
    u32 *pixels = malloc(4 * width * height);
    if (!pixels)
        return;
    for (int i = 0; i < width * height; ++i)
        pixels[i] = 0xfff0f0f0;
    for (int i = 0, x = 0; i < t->count && x < width; ++i) {
        ToolbarButton *b = &t->buttons[i];
        int span = toolbar_span(t, b);
        if (!span)
            continue;
        int enabled = b->state & 4;
        if (b->style & 1) {
            if (x + span/2 < width)
                for (int y = 3; y < height - 3 && y < t->height - 3; ++y)
                    pixels[y * width + x + span/2] = 0xffb0b0b0;
        } else {
            if (i == t->pressed || (b->state & 3))
                for (int y = 1; y < height && y < t->height - 1; ++y)
                    for (int j = x + 1; j < width && j < x + span - 1; ++j)
                        pixels[y * width + j] = 0xffbedcf9;
            uintptr_t list = !enabled && t->lists[2] ? t->lists[2] : t->lists[0];
            if (list && b->image >= 0)
                wxe_toolbar_icon(list, b->image, pixels, width, height, x, 0,
                                 x + span, t->height, enabled || t->lists[2]);
        }
        x += span;
    }
    WxeControlPixels(h, width, height, pixels);
    free(pixels);
}

static uintptr_t toolbar_proc(uintptr_t h, u32 m, uintptr_t w, uintptr_t l) {
    Toolbar *t = (Toolbar *)GetWindowLongPtrW(h, 0);
    if (m == 1) {
        t = malloc(sizeof *t);
        if (!t)
            return UINTPTR_MAX;
        *t = (Toolbar){.width = 24, .height = 24, .pressed = -1};
        SetWindowLongPtrW(h, 0, (uintptr_t)t);
        return 0;
    }
    if (!t)
        return DefWindowProcW(h, m, w, l);
    uintptr_t result = 1;
    switch (m) {
    case 0x82:
        SetWindowLongPtrW(h, 0, 0);
        if (t->owned_list) ImageList_Destroy(t->owned_list);
        free(t);
        return 0;
    case 15:
        toolbar_paint(h, t);
        return 0;
    case 0x201: case 0x202: {
        int idx = toolbar_hit(t, (int16_t)l, (int16_t)(l >> 16));
        int was = t->pressed;
        t->pressed = -1;
        if (idx >= 0 && (t->buttons[idx].state & 4)) {
            if (m == 0x201)
                t->pressed = idx;
            else if (was == idx) {
                if (t->buttons[idx].style & 2)
                    t->buttons[idx].state ^= 1;
                InvalidateRect(h, NULL, 0);
                return SendMessageW(GetWindowLongPtrW(h, -8), 0x111,
                                    t->buttons[idx].command & 0xffff, h);
            }
        }
        result = 0;
        break;
    }
    case 0x41e: return w == sizeof(ToolbarButton); // TB_BUTTONSTRUCTSIZE
    case 0x414: case 0x444: // TB_ADDBUTTONSA/W
        if (!l || w > (uintptr_t)(512 - t->count))
            return 0;
        for (unsigned i = 0; i < w; ++i)
            t->buttons[t->count++] = ((ToolbarButton *)l)[i];
        break;
    case 0x416: // TB_DELETEBUTTON
        if (w >= (uintptr_t)t->count)
            return 0;
        --t->count;
        for (int i = (int)w; i < t->count; ++i)
            t->buttons[i] = t->buttons[i+1];
        t->pressed = -1;
        break;
    case 0x417: // TB_GETBUTTON
        if (!l || w >= (uintptr_t)t->count)
            return 0;
        *(ToolbarButton *)l = t->buttons[w];
        return 1;
    case 0x418: return t->count;
    case 0x419: return (uintptr_t)toolbar_index(t, (int)w);
    case 0x401: case 0x402: case 0x403: case 0x404: case 0x405:
    case 0x409: case 0x40a: case 0x40b: case 0x40c: case 0x40d:
    case 0x411: case 0x412: {
        int idx = toolbar_index(t, (int)w);
        if (idx < 0)
            return m == 0x412 ? UINTPTR_MAX : 0;
        ToolbarButton *b = t->buttons + idx;
        if (m == 0x412)
            return b->state;
        if (m == 0x411)
            b->state = (unsigned char)l;
        else {
            static const unsigned char bits[] = {4, 1, 2, 8, 16};
            int bit = bits[(m - 1) & 7];
            if (m >= 0x409)
                return !!(b->state & bit);
            b->state = (b->state & ~bit) | ((l & 0xffff) ? bit : 0);
        }
        break;
    }
    case 0x41d: case 0x433: { // TB_GETITEMRECT / TB_GETRECT
        int idx = m == 0x41d ? (int)w : toolbar_index(t, (int)w);
        if (!l || idx < 0 || idx >= t->count || !toolbar_span(t, t->buttons + idx))
            return 0;
        int *r = (int *)l;
        r[0] = toolbar_offset(t, idx);
        r[1] = 0;
        r[2] = r[0] + toolbar_span(t, t->buttons + idx);
        r[3] = t->height;
        return 1;
    }
    case 0x41f: case 0x420: // button or bitmap size
        if (!(l & 65535) || (l & 65535) > 1024 || !(l >> 16) || (l >> 16) > 1024)
            return 0;
        t->width = (l & 65535) + (m == 0x420 ? 7 : 0);
        t->height = (l >> 16) + (m == 0x420 ? 6 : 0);
        break;
    case 0x43a: return (t->height << 16) | t->width;
    case 0x421: { // TB_AUTOSIZE
        int r[4];
        if (GetClientRect(GetWindowLongPtrW(h, -8), r))
            SetWindowPos(h, 0, 0, 0, r[2], t->height, 0x16);
        return 0;
    }
    case 0x430: case 0x431: case 0x434: case 0x435: case 0x436: case 0x437: {
        int idx = m <= 0x431 ? 0 : m <= 0x435 ? 1 : 2;
        result = t->lists[idx];
        if (m & 1)
            return result;
        t->lists[idx] = l;
        break;
    }
    case 0x453: // TB_GETMAXSIZE
        if (!l)
            return 0;
        ((int *)l)[0] = toolbar_offset(t, t->count);
        ((int *)l)[1] = t->height;
        return 1;
    default: return DefWindowProcW(h, m, w, l);
    }
    InvalidateRect(h, NULL, 0);
    return result;
}

static int register_toolbar(void) {
    static u16 atom;
    static u32 guard;
    while (__atomic_exchange_n(&guard, 1, __ATOMIC_ACQUIRE))
        __asm__ volatile("pause");
    if (!atom) {
        uintptr_t wc[10] = {80 | (0x4000ull << 32), (uintptr_t)toolbar_proc, 8ull << 32, 0, 0, 0, 16, 0,
                            (uintptr_t)L"ToolbarWindow32", 0};
        atom = RegisterClassExW(wc);
    }
    __atomic_store_n(&guard, 0, __ATOMIC_RELEASE);
    return atom != 0;
}
#include "classic64.h"
void WIN(InitCommonControls, 0) InitCommonControls(void) {
    register_toolbar();
    legacy_register(255);
}
int WIN(InitCommonControlsEx, 4) InitCommonControlsEx(const u32 *request) {
    if (!request || request[0] != 8)
        return fail(87);
    if (request[1] & ~(255u | 512u | 1024u | 16384u))
        return fail(50);
    if ((request[1] & 4) && !register_toolbar())
        return 0;
    return legacy_register(request[1]);
}

uintptr_t WIN(CreateToolbarEx, 52)
CreateToolbarEx(uintptr_t parent, u32 style, u32 id, int images, uintptr_t module,
                uintptr_t source, const ToolbarButton *buttons, int count,
                int bw, int bh, int iw, int ih, u32 size) {
    if (!parent || size != sizeof(ToolbarButton) || count < 0 || count > 512 ||
        (count && !buttons) || images < 0 || images > 1024 || !register_toolbar())
        return 0;
    if (iw <= 0) iw = 16;
    if (ih <= 0) ih = 15;
    if (iw > 256 || ih > 256 || bw > 1024 || bh > 1024) return 0;
    if (bw <= 0) bw = iw + 7;
    if (bh <= 0) bh = ih + 6;
    int r[4];
    if (!GetClientRect(parent, r)) return 0;
    uintptr_t h = CreateWindowExW(0, (uintptr_t)L"ToolbarWindow32", L"", style | 0x40000000,
                                  0, 0, r[2], bh, parent, id, 0, NULL);
    if (!h) return 0;
    Toolbar *t = (Toolbar *)GetWindowLongPtrW(h, 0);
    if (!t) goto error;
    if (images) {
        uintptr_t bitmap = module ? LoadBitmapW(module, (const u16 *)source) : source;
        if (!bitmap) goto error;
        t->owned_list = ImageList_Create(iw, ih, 0x21, images, 1);
        int start = ImageList_AddMasked(t->owned_list, bitmap, 0xff000000u);
        if (module) DeleteObject(bitmap);
        if (start < 0) goto error;
        t->lists[0] = t->owned_list;
    }
    t->width = bw;
    t->height = bh;
    if (count && !SendMessageW(h, 0x444, count, (uintptr_t)buttons)) goto error;
    return h;
error:
    DestroyWindow(h);
    return 0;
}
