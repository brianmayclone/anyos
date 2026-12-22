// SPDX-License-Identifier: MIT
// PE32 device bitmaps. Retain the pixels during a control transfer even
// when another thread deletes the application's handle.
DISPATCH_IMPORT uintptr_t __stdcall CreateFileW(const u16 *, u32, u32, const void *, u32, u32, uintptr_t);
DISPATCH_IMPORT int __stdcall CloseHandle(uintptr_t);
DISPATCH_IMPORT int __stdcall ReadFile(uintptr_t, void *, u32, u32 *, void *);
DISPATCH_IMPORT int __stdcall GetFileSizeEx(uintptr_t, int64_t *);

static Slot bitmaps[128];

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
        __builtin_memcpy(copy, image->pixels, bytes);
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
    u32 depth = image->bitmap_depth ? image->bitmap_depth : 32;
    u32 stride = ((image->width * depth + 15) / 16) * 2;
    u32 info[6] = {0, image->width, image->height, stride, (depth << 16) | 1, 0};
    release(image);
    if (out && size < (int)sizeof(info)) {
        SetLastError(122);
        return 0;
    }
    if (out)
        __builtin_memcpy(out, info, sizeof(info));
    return sizeof(info);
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
    Icon *image = malloc(sizeof(Icon) + 4 * w * h);
    if (!image) {
        SetLastError(8);
        return 0;
    }
    *image = (Icon){w, h, 1, {.bitmap_depth = depth}};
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
        }
    }
    return publish_bitmap(image);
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
        *pixels = to->image->pixels;
        *width = to->image->width;
        *height = to->image->height;
    }
    unlock();
    return 1;
}

static u32 load_bitmap(u32 module, const u16 *name, int w, int h, u32 flags) {
    if (!name || (flags & ~0x10u) || ((flags & 0x10) && (uintptr_t)name <= 65535)) {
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
                word(p) == 0x4d42 && dword(p + 10) >= 54)
                image = bitmap_dib(p + 14, got - 14, dword(p + 10) - 14, w, h);
            free(p);
        }
        CloseHandle(file);
    } else {
        Resource *r = FindResourceW(module, name, (const u16 *)2);
        if (!r)
            return 0;
        image = bitmap_dib((const u8 *)r->address, r->length, 0, w, h);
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
    int ok = wxe_call(0x160, hwnd, image->width, image->height, U(image->pixels));
    release(image);
    return ok;
}
