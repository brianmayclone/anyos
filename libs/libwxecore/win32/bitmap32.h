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

int wxe_bitmap_info(u32 h, int size, u8 *out) {
    Icon *image = bitmap_ref(h, 0);
    if (!image)
        return 0;
    u32 info[6] = {0, image->width, image->height, 4 * image->width, 0x200001, 0};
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
