// SPDX-License-Identifier: MIT
#pragma once

// Logical fonts are PE-local objects. The host gets a bounded pixel
// height, never a LOGFONT pointer or an arbitrary widget ID.
int __stdcall WideCharToMultiByte(u32, u32, const u16 *, int, char *, int, const char *, int *);
enum { FONT_BASE = 0x5e000000 };
typedef struct {
    int height, width, escapement, orientation, weight;
    u8 italic, underline, strikeout, charset, output, clip, quality, pitch;
} FontAttributes;
typedef struct {
    FontAttributes attr;
    u16 face[32];
} LogicalFont;
_Static_assert(sizeof(FontAttributes) == 28 && sizeof(LogicalFont) == 92, "LOGFONTW layout");
static LogicalFont fonts[64];
static u32 font_ids[64], font_counter;
enum { FONT_SLOTS = 256 }; // One per PE32 window, including template controls.
static struct {
    u32 hwnd, font;
} selected[FONT_SLOTS];
static const LogicalFont *font_object(u32 h) {
    static const LogicalFont fallback = {.attr = {.height = 16, .width = 8, .weight = 400},
                                         .face = L"System"};
    if (stock_font(h))
        return &fallback;
    unsigned i = h & 63;
    if ((h >> 24) != (FONT_BASE >> 24) || __atomic_load_n(font_ids + i, __ATOMIC_ACQUIRE) != h)
        return NULL;
    return &fonts[i];
}
static u32 create_font(const FontAttributes *attr, const void *face, int wide) {
    LogicalFont value = {.attr = *attr};
    // LF_FACESIZE includes the terminator. Only convert at an ANSI boundary.
    if (face) {
        if (wide) {
            const u16 *name = face;
            for (int j = 0; j < 31 && name[j]; j++)
                value.face[j] = name[j];
            if ((value.face[30] & 0xfc00) == 0xd800)
                value.face[30] = 0;
        } else {
            const char *name = face;
            int len = 0;
            while (len < 31 && name[len])
                len++;
            if (len && !MultiByteToWideChar(0, 0, name, len, value.face, 31))
                return 0;
        }
    }
    for (unsigned i = 0; i < 64; i++) {
        u32 empty = 0;
        if (!__atomic_compare_exchange_n(font_ids + i, &empty, UINT32_MAX, 0, __ATOMIC_ACQUIRE,
                                         __ATOMIC_RELAXED))
            continue;
        u32 serial = __atomic_add_fetch(&font_counter, 1, __ATOMIC_RELAXED);
        u32 id = FONT_BASE | ((serial & 0x3ffff) << 6) | i;
        fonts[i] = value;
        __atomic_store_n(font_ids + i, id, __ATOMIC_RELEASE);
        return id;
    }
    SetLastError(8);
    return 0;
}
static u32 indirect_font(const void *font, int wide) {
    if (!font) {
        SetLastError(87);
        return 0;
    }
    FontAttributes attr;
    __builtin_memcpy(&attr, font, sizeof(attr));
    return create_font(&attr, (const u8 *)font + sizeof(attr), wide);
}
u32 WIN(CreateFontIndirectA, 4) CreateFontIndirectA(const void *font) { return indirect_font(font, 0); }
u32 WIN(CreateFontIndirectW, 4) CreateFontIndirectW(const void *font) { return indirect_font(font, 1); }
u32 WIN(CreateFontW, 56)
    CreateFontW(int height, int width, int escapement, int orientation, int weight, u32 italic, u32 underline,
                u32 strikeout, u32 charset, u32 output, u32 clip, u32 quality, u32 pitch, const u16 *face) {
    FontAttributes attr = {height,    width,   escapement, orientation, weight,  italic, underline,
                           strikeout, charset, output,     clip,        quality, pitch};
    return create_font(&attr, face, 1);
}
u32 WIN(CreateFontA, 56)
    CreateFontA(int height, int width, int escapement, int orientation, int weight, u32 italic, u32 underline,
                u32 strikeout, u32 charset, u32 output, u32 clip, u32 quality, u32 pitch, const char *face) {
    FontAttributes attr = {height,    width,   escapement, orientation, weight,  italic, underline,
                           strikeout, charset, output,     clip,        quality, pitch};
    return create_font(&attr, face, 0);
}

static int drop_font(u32 h) {
    for (unsigned i = 0; i < FONT_SLOTS; i++)
        if (selected[i].font == h)
            return 0;
    return __atomic_compare_exchange_n(font_ids + (h & 63), &h, 0, 0, __ATOMIC_RELEASE, __ATOMIC_RELAXED);
}
// A program can select the dialog font into another window or a saved
// DC. Retry destruction only when a selection changes, under the DC lock.
static u32 retired[64], retired_count;
static void collect_dialog_fonts(void) {
    for (unsigned i = 0; retired_count && i < 64; ++i) {
        u32 h = retired[i];
        if (h && (!font_object(h) || (!in_use(h) && drop_font(h)))) {
            retired[i] = 0;
            --retired_count;
        }
    }
}
void wxe_release_dialog_font(u32 h) {
    enter_dc();
    if (font_object(h) && (in_use(h) || !drop_font(h))) {
        if (!retired[h & 63]) ++retired_count;
        retired[h & 63] = h;
    }
    leave_dc();
}

u32 wxe_font_message(u32 hwnd, u32 msg, u32 h) {
    if (!hwnd)
        return 0;
    if (msg != 0x31) {
        int height = 13;
        if (h) {
            const LogicalFont *font = font_object(h);
            if (!font)
                return 0;
            int n = font->attr.height;
            if (n < -256 || n > 256)
                return 0;
            if (n)
                height = n < 0 ? -n : n;
        }
        if (!wxe_call(0x149, hwnd, height, 0, 0))
            return 0;
        wxe_bind_font(hwnd, h);
        return 0;
    }
    enter_dc();
    u32 result = 0;
    for (unsigned i = 0; i < FONT_SLOTS; i++)
        if (selected[i].hwnd == hwnd) {
            result = selected[i].font;
            break;
        }
    leave_dc();
    return result;
}
void wxe_bind_font(u32 hwnd, u32 h) {
    enter_dc();
    unsigned slot = FONT_SLOTS;
    for (unsigned i = 0; i < FONT_SLOTS; i++) {
        if (selected[i].hwnd == hwnd) {
            slot = i;
            break;
        }
        if (!selected[i].hwnd && slot == FONT_SLOTS) slot = i;
    }
    if (slot < FONT_SLOTS) {
        selected[slot].hwnd = h ? hwnd : 0;
        selected[slot].font = h;
        collect_dialog_fonts();
    }
    leave_dc();
}
