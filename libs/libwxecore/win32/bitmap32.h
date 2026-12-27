// SPDX-License-Identifier: MIT
#include "dib_mirror.h"
// PE32 device bitmaps. Retain the pixels during a control transfer even
// when another thread deletes the application's handle.
DISPATCH_IMPORT uintptr_t __stdcall CreateFileW(const u16 *, u32, u32, const void *, u32, u32, uintptr_t);
DISPATCH_IMPORT int __stdcall CloseHandle(uintptr_t);
DISPATCH_IMPORT int __stdcall ReadFile(uintptr_t, void *, u32, u32 *, void *);
DISPATCH_IMPORT int __stdcall GetFileSizeEx(uintptr_t, int64_t *);

static Slot bitmaps[128];
// Drawing treats device bitmaps as opaque. A 32-bit bitmap created with bits
// keeps the caller's alpha in a second plane until a DC can change it.
// A borrowed bitmap draws into memory of the caller, see dc_memory.c.
// A section shows its memory to the program. With MIRRORED that is a copy in
// the layout of the program, and a DibMirror follows the pixels.
enum { ALPHA_PLANE = 0x100, BORROWED = 0x200, SECTION = 0x400, MIRRORED = 0x800 };
static DibMirror *mirror_of(Icon *image) {
    return image->bitmap_depth & MIRRORED ? (DibMirror *)(void *)(image->pixels + image->width * image->height) : NULL;
}
static u32 *pixels_of(Icon *image) {
    return image->bitmap_depth & BORROWED ? *(u32 **)(void *)image->pixels : image->pixels;
}

static Icon *bitmap_ref(u32 h, int remove) {
    lock();
    Slot *s = &bitmaps[h & 127];
    Icon *image = h && s->handle == h ? s->image : NULL;
    if (remove && s->group) image = NULL; // selected into a memory DC
    if (image) {
        if (remove)
            *s = (Slot){0};
        else
            __atomic_add_fetch(&image->refs, 1, __ATOMIC_RELAXED);
    }
    unlock();
    if (!image)
        SetLastError(6);
    return image;
}

int wxe_delete_bitmap(u32 h) {
    Icon *image = bitmap_ref(h, 1);
    if (!image)
        return 0;
    release(image);
    return 1;
}

// Copy the DDB while the reference keeps its storage alive. A brush
// remains usable after the application edits or deletes the source.
u32 *wxe_bitmap_snapshot(u32 h, int *width, int *height, int *mono) {
    Icon *image = bitmap_ref(h, 0);
    if (!image) return NULL;
    size_t bytes = image->width * image->height * sizeof(u32);
    u32 *copy = malloc(bytes);
    if (copy) {
        wxe_dib_load(mirror_of(image));
        __builtin_memcpy(copy, pixels_of(image), bytes);
        *width = image->width;
        *height = image->height;
        *mono = image->bitmap_depth == 1;
    } else {
        SetLastError(8);
    }
    release(image);
    return copy;
}

int wxe_bitmap_info(u32 h, int size, u8 *out) {
    Icon *image = bitmap_ref(h, 0);
    if (!image)
        return 0;
    u32 depth = image->bitmap_depth ? image->bitmap_depth & 255 : 32;
    // BITMAP, and for a section also the rest of DIBSECTION.
    enum { BITMAP_BYTES = 24 };
    u32 stride = ((image->width * depth + 15) / 16) * 2, info[21] = {0, image->width, image->height};
    int section = image->bitmap_depth & SECTION;
    if (section) {
        const DibMirror *m = mirror_of(image);
        stride = wxe_dib_stride(image->width, depth);
        info[5] = m ? U(m->rows) : U(image->pixels);
        info[6] = 40, info[7] = image->width, info[8] = image->height;
        info[9] = (depth << 16) | 1, info[11] = stride * image->height;
        if (depth <= 8) info[14] = 1u << depth;
    }
    info[3] = stride, info[4] = (depth << 16) | 1;
    release(image);
    if (out && size < BITMAP_BYTES) {
        SetLastError(122);
        return 0;
    }
    int bytes = section && size >= (int)sizeof info ? (int)sizeof info : BITMAP_BYTES;
    if (out)
        __builtin_memcpy(out, info, bytes);
    return out ? bytes : BITMAP_BYTES;
}

static Icon *bitmap_dib(const u8 *p, u32 n, u32 offset, u32 w, u32 h) {
    if (n < 40 || n > 16 * 1024 * 1024)
        return NULL;
    u32 sw = dword(p + 4), sh = dword(p + 8);
    if (sh >> 31)
        sh = 0u - sh;
    if (!w) w = sw;
    if (!h) h = sh;
    if (!sw || !sh || sw > 8192 || sh > 8192 || w > 8192 || h > 8192 || w * h > 1024 * 1024)
        return NULL;
    return decode(p, n, w, h, sw, sh, 1, offset);
}

static u32 publish_bitmap(Icon *image) {
    lock();
    for (unsigned j = 0; j < 128; j++) {
        if (!bitmaps[j].handle) {
            u32 handle = 0x57000000 | ((++sequence & 0x1ffff) << 7) | j;
            bitmaps[j] = (Slot){handle, 0, image};
            unlock();
            return handle;
        }
    }
    unlock();
    release(image);
    SetLastError(8);
    return 0;
}

u32 WIN(CreateBitmap, 20) CreateBitmap(u32 w, u32 h, u32 planes, u32 depth, const u8 *bits) {
    if (planes != 1 || (depth != 1 && depth != 24 && depth != 32) ||
        (int)w < 0 || (int)h < 0) {
        SetLastError(87);
        return 0;
    }
    if (!w || !h) {
        w = h = depth = 1;
        bits = NULL;
    }
    if (!w || !h || w > 8192 || h > 8192 || w * h > 16777216) {
        SetLastError(87);
        return 0;
    }
    int alpha = bits && depth == 32;
    Icon *image = malloc(sizeof(Icon) + (4 * w * h << alpha));
    if (!image) {
        SetLastError(8);
        return 0;
    }
    *image = (Icon){w, h, 1, {.bitmap_depth = depth | (alpha ? ALPHA_PLANE : 0)}};
    // Unlike DIBs, DDB scan lines are top-down and WORD aligned.
    u32 stride = ((w * depth + 15) / 16) * 2;
    for (u32 y = 0; y < h; ++y) {
        const u8 *row = bits ? bits + y * stride : NULL;
        for (u32 x = 0; x < w; ++x) {
            u32 rgb = 0;
            if (row && depth == 1) {
                if (row[x / 8] & (0x80 >> (x % 8))) rgb = 0xffffff;
            } else if (row) {
                const u8 *p = row + x * (depth / 8);
                rgb = word(p) | p[2] << 16;
            }
            image->pixels[y * w + x] = 0xff000000 | rgb;
            if (alpha) image->pixels[(h + y) * w + x] = dword(row + x * 4);
        }
    }
    return publish_bitmap(image);
}

u32 wxe_borrow_bitmap(u32 *pixels, u32 w, u32 h) {
    Icon *image = malloc(sizeof(Icon) + sizeof pixels);
    if (!image) return 0;
    *image = (Icon){w, h, 1, {.bitmap_depth = 32 | BORROWED}};
    *(u32 **)(void *)image->pixels = pixels;
    return publish_bitmap(image);
}

const u32 *wxe_bitmap_pixels(uintptr_t h, int *width, int *height, int *stride) {
    Icon *image = bitmap_ref(h, 0);
    if (!image) return NULL;
    *width = *stride = image->width;
    *height = image->height;
    const u32 *pixels = pixels_of(image);
    wxe_dib_load(mirror_of(image));
    if (image->bitmap_depth & ALPHA_PLANE) pixels += image->width * image->height;
    release(image); // The caller must not delete the bitmap during this call.
    return pixels;
}

// The fourth byte of a section with 32 bits belongs to the program.
static int program_alpha(Icon *image) {
    const DibMirror *m = mirror_of(image);
    return (image->bitmap_depth & SECTION) && (!m || m->depth == 32);
}
// GDI writes 0 into the fourth byte of pixels that belong to the program.
int wxe_bitmap_lent(u32 h) {
    lock();
    const Slot *slot = &bitmaps[h & 127];
    int lent = h && slot->handle == h && (slot->image->bitmap_depth & BORROWED || program_alpha(slot->image));
    unlock();
    return lent;
}
// The mirror of a bitmap stays valid while the bitmap is selected into a DC.
DibMirror *wxe_bitmap_mirror(u32 h) {
    lock();
    const Slot *slot = &bitmaps[h & 127];
    DibMirror *mirror = h && slot->handle == h ? mirror_of(slot->image) : NULL;
    unlock();
    return mirror;
}
const u32 *wxe_pixels_of(u32 h, int *width, int *height) {
    int stride;
    return wxe_bitmap_pixels(h, width, height, &stride);
}

int wxe_has_alpha(u32 h) {
    Icon *image = bitmap_ref(h, 0);
    if (!image) return 0;
    int has = image->bitmap_depth & ALPHA_PLANE || program_alpha(image);
    release(image);
    return has;
}

// With 32 bits and the first row on top, the memory of the section is the
// bitmap itself. Any other layout gets a mirror.
static u32 mirrored_section(u32 w, u32 h, u32 depth, int bottom_up, const u32 *colors, u32 count, void **out) {
    if (!w || !h || w > 8192 || h > 8192 || w * h > 16777216) {
        SetLastError(87);
        return 0;
    }
    u32 stride = wxe_dib_stride(w, depth), head = sizeof(Icon) + 4 * w * h + sizeof(DibMirror);
    u32 table = head;
    if (depth <= 8) head += 256 * 4;
    Icon *image = malloc(head + stride * h);
    if (!image) {
        SetLastError(8);
        return 0;
    }
    __builtin_memset(image, 0, head + stride * h);
    *image = (Icon){w, h, 1, {.bitmap_depth = depth | SECTION | MIRRORED}};
    DibMirror *m = mirror_of(image);
    u8 *rows = (u8 *)image + head;
    *m = (DibMirror){rows, image->pixels, w, h, stride, depth, bottom_up, 0xff000000, 0,
                     depth <= 8 ? (u32 *)(void *)((u8 *)image + table) : NULL};
    if (depth <= 8) wxe_dib_colors(m, 0, count, NULL, colors);
    *out = rows;
    return publish_bitmap(image);
}
u32 WIN(CreateDIBSection, 24) CreateDIBSection(u32 dc, const u8 *info, u32 usage, void **out, u32 mapping, u32 offset) {
    (void)dc;
    (void)offset;
    if (out) *out = NULL;
    if (!out || !info || usage || dword(info) < 40 || word(info + 12) != 1) {
        SetLastError(87);
        return 0;
    }
    u32 compression = dword(info + 16);
    int height = (int)dword(info + 8);
    u32 depth = word(info + 14), used = dword(info + 32);
    int indexed = depth == 1 || depth == 4 || depth == 8;
    if (indexed && (!used || used > 1u << depth)) used = 1u << depth;
    if (mapping || !height || (depth != 24 && depth != 32 && !indexed) || (compression && (compression != 3 || depth != 32)) ||
        (compression && (dword(info + 40) != 0xff0000 || dword(info + 44) != 0xff00 || dword(info + 48) != 0xff))) {
        SetLastError(50);
        return 0;
    }
    if (height > 0 || depth != 32)
        return mirrored_section(dword(info + 4), height < 0 ? 0u - (u32)height : (u32)height, depth, height > 0,
                                (const u32 *)(const void *)(info + dword(info)), used, out);
    u32 h = CreateBitmap(dword(info + 4), 0u - (u32)height, 1, 32, NULL);
    Icon *image = h ? bitmap_ref(h, 0) : NULL;
    if (!image) return 0;
    image->bitmap_depth |= SECTION;
    __builtin_memset(image->pixels, 0, 4 * image->width * image->height);
    *out = image->pixels;
    release(image);
    return h;
}

u32 wxe_create_bitmap(u32 w, u32 h) {
    return CreateBitmap(w, h, 1, 32, NULL);
}

int wxe_bitmap_mono(u32 h) {
    lock();
    Slot *s = &bitmaps[h & 127];
    int mono = h && s->handle == h && s->image->bitmap_depth == 1;
    unlock();
    return mono;
}

// CBM_INIT supplies a BITMAPINFO and a separate, DWORD-aligned row array.
// The source height sign sets the orientation independently of the DDB.
u32 wxe_create_dibitmap(const u8 *header, u32 init, const u8 *bits, const u8 *info, u32 usage) {
    if (!header || dword(header) != 40 || word(header + 12) != 1 || usage ||
        (init && init != 4)) goto invalid;
    u32 w = dword(header + 4), h = dword(header + 8);
    if (h >> 31) h = 0u - h;
    if (!init) return wxe_create_bitmap(w, h);
    if (!w || !h || w > 8192 || h > 8192 || w * h > 16777216 ||
        !info || !bits || dword(info) != 40 ||
        (dword(info + 8) != h && dword(info + 8) != 0u - h)) goto invalid;
    Icon *image = decode_pixels(info, 40, w, h, w, h, 1, 0, bits);
    return image ? publish_bitmap(image) : 0;
invalid:
    SetLastError(87);
    return 0;
}

// Bitmap slots use the icon group's field for exclusive DC ownership.
// Change both slots under the same lock as deletion. Zero means stock.
int wxe_bind_bitmap(u32 dc, u32 old, u32 next, u32 **pixels, u32 *width, u32 *height) {
    lock();
    Slot *from = &bitmaps[old & 127], *to = &bitmaps[next & 127];
    if ((old && (from->handle != old || from->group != dc)) ||
        (next && (to->handle != next || (to->group && to->group != dc)))) {
        unlock();
        SetLastError(6);
        return 0;
    }
    if (old) from->group = 0;
    if (next) {
        to->group = dc;
        to->image->bitmap_depth &= ~ALPHA_PLANE;
        *pixels = pixels_of(to->image);
        *width = to->image->width;
        *height = to->image->height;
    }
    unlock();
    return 1;
}

// LR_LOADTRANSPARENT: the colour of the first pixel becomes that of a window.
// It applies to a DIB with a colour table only.
u32 __stdcall GetSysColor(int);
static void clear_backdrop(u8 *dib, u32 n, u32 offset) {
    if (n < 40 || dword(dib) != 40) return;
    u32 depth = word(dib + 14), colors = dword(dib + 32);
    if (depth != 1 && depth != 4 && depth != 8) return;
    if (!colors) colors = 1u << depth;
    if (!offset) offset = 40 + 4 * colors;
    if (colors > 256 || offset >= n || 40 + 4 * colors > offset) return;
    u32 key = dib[offset] >> (8 - depth), window = GetSysColor(5); // COLOR_WINDOW
    if (key >= colors) return;
    u8 *entry = dib + 40 + 4 * key;
    entry[0] = window >> 16, entry[1] = window >> 8, entry[2] = window;
}

#include "check_boxes.h"
u32 wxe_checkbox_bitmap(void) {
    u32 pixels[CHECK_SHEET_W];
    u32 h = CreateBitmap(CHECK_SHEET_W, CHECK_SHEET_H, 1, 32, NULL);
    Icon *image = h ? bitmap_ref(h, 0) : NULL;
    if (!image) return 0;
    for (int j = 0; j < CHECK_SHEET_H; ++j) {
        for (int i = 0; i < CHECK_SHEET_W; ++i) pixels[i] = 0xff000000 | check_sheet_pixel(i, j);
        __builtin_memcpy(image->pixels + j * CHECK_SHEET_W, pixels, sizeof pixels);
    }
    release(image);
    return h;
}

static u32 load_bitmap(u32 module, const u16 *name, int w, int h, u32 flags) {
    if (!name || (flags & ~0x30u) || ((flags & 0x10) && (uintptr_t)name <= 65535)) {
        SetLastError(87);
        return 0;
    }
    Icon *image = NULL;
    if (flags & 0x10) { // LR_LOADFROMFILE
        u32 file = CreateFileW(name, 0x80000000u, 1, NULL, 3, 0, 0);
        if (file == UINT32_MAX)
            return 0;
        int64_t n;
        u32 got;
        if (GetFileSizeEx(file, &n) && n >= 54 && n <= 16 * 1024 * 1024) {
            u8 *p = malloc((u32)n);
            if (p && ReadFile(file, p, (u32)n, &got, NULL) && got == (u32)n &&
                word(p) == 0x4d42 && dword(p + 10) >= 54) {
                if (flags & 0x20) clear_backdrop(p + 14, got - 14, dword(p + 10) - 14);
                image = bitmap_dib(p + 14, got - 14, dword(p + 10) - 14, w, h);
            }
            free(p);
        }
        CloseHandle(file);
    } else {
        Resource *r = FindResourceW(module, name, (const u16 *)2);
        if (!r)
            return 0;
        u8 *copy = flags & 0x20 && r->length <= 16 * 1024 * 1024 ? malloc(r->length) : NULL;
        if (copy) {
            __builtin_memcpy(copy, (const u8 *)r->address, r->length);
            clear_backdrop(copy, r->length, 0);
        }
        image = bitmap_dib(copy ? copy : (const u8 *)r->address, r->length, 0, w, h);
        free(copy);
    }
    if (!image) {
        SetLastError(13);
        return 0;
    }
    return publish_bitmap(image);
}

int wxe_present_bitmap(u32 hwnd, u32 h) {
    u32 blank = 0;
    if (!h)
        return wxe_call(0x160, hwnd, 1, 1, U(&blank));
    Icon *image = bitmap_ref(h, 0);
    if (!image)
        return 0;
    wxe_dib_load(mirror_of(image));
    int ok = wxe_call(0x160, hwnd, image->width, image->height, U(image->pixels));
    release(image);
    return ok;
}
