// SPDX-License-Identifier: MIT
// USER32 application icons. Resource directories are packed little-endian,
// including DWORDs at odd multiples of two. Decode in the PE process.
#include "resource.h"
#include "pointer.h"
#include "icon_bits.h"
#include "image_list_object.h"
#ifndef _M_IX86
typedef uint8_t u8;
int wxe_png(const u8 *, u32, u32, u32 *, u32 *, u32 **);
DISPATCH_IMPORT int WxeSetCursorVisible(int, u32, const u32 *);
DISPATCH_IMPORT int WxeWindowIcon(uintptr_t, u32, u32, const u32 *);
DISPATCH_IMPORT u32 WxeWindowClassAtom(uintptr_t, int);
#endif

void *malloc(size_t);
void free(void *);
DISPATCH_IMPORT u32 __stdcall GetLastError(void);
DISPATCH_IMPORT int __stdcall GetSystemMetrics(int);
DISPATCH_IMPORT int __stdcall MultiByteToWideChar(u32, u32, const char *, int, u16 *, int);
int gdip_copy_argb(u32 *pixels, int width, int height, void **out);

static u32 word(const u8 *p) { return p[0] | p[1] << 8; }
static u32 dword(const u8 *p) { return word(p) | word(p + 2) << 16; }

typedef struct {
    u32 width, height, refs;
    union {
        u32 cursor_shape;
        u32 bitmap_depth; // Only the separate bitmap handle table uses this field.
    };
    u32 pixels[];
} Icon;
typedef struct {
    uintptr_t handle, group;
    Icon *image;
} Slot;
enum { SLOTS = 1024 };
static Slot slots[SLOTS];
static u32 sequence;
static u8 busy;
static void lock(void) {
    while (__atomic_test_and_set(&busy, __ATOMIC_ACQUIRE))
        __asm__ volatile("pause");
}
static void unlock(void) { __atomic_clear(&busy, __ATOMIC_RELEASE); }

static void release(Icon *i) {
    if (!__atomic_sub_fetch(&i->refs, 1, __ATOMIC_ACQ_REL))
        free(i);
}
static Icon *acquire(uintptr_t h) {
    Slot *s = &slots[h & (SLOTS - 1)];
    lock();
    Icon *i = h && s->handle == h ? s->image : NULL;
    if (i)
        __atomic_add_fetch(&i->refs, 1, __ATOMIC_RELAXED);
    unlock();
    if (!i)
        SetLastError(1402);
    return i;
}

// The mapped group address identifies both the module and its resource.
// Only metadata changes under the lock. Allocations and GDI+ run outside.
static uintptr_t shared(uintptr_t group, u32 w, u32 h) {
    for (unsigned j = 0; j < SLOTS; j++) {
        Slot *s = slots + j;
        if (s->image && s->group == group && s->image->width == w && s->image->height == h)
            return s->handle;
    }
    return 0;
}
static uintptr_t publish(Icon *i, uintptr_t group) {
    lock();
    uintptr_t h = group ? shared(group, i->width, i->height) : 0;
    for (unsigned j = 0; !h && j < SLOTS; j++) {
        if (slots[j].handle)
            continue;
        h = 0x59000000 | ((++sequence & 0x3fff) << 10) | j;
        slots[j] = (Slot){h, group, i};
        i = NULL;
    }
    unlock();
    if (i)
        release(i);
    if (!h)
        SetLastError(8);
    return h;
}

#ifdef _M_IX86
const u32 *wxe_bitmap_pixels(uintptr_t, int *, int *, int *);
u32 __stdcall CreateBitmap(u32, u32, u32, u32, const u8 *);
int __stdcall DeleteObject(u32);
#else
extern const u32 *wxe_bitmap_pixels(uintptr_t, int *, int *, int *);
extern uintptr_t CreateBitmap(int, int, unsigned, unsigned, const void *);
extern int DeleteObject(uintptr_t);
#endif
typedef struct {
    u32 icon, x, y;
    uintptr_t mask, color;
} IconInfo;

// Color icons and cursors have independent caller-owned color and mask
// bitmaps. Normalize bottom-up DIBs and retain a private ARGB copy.
uintptr_t WIN(CreateIconIndirect, 4) CreateIconIndirect(const IconInfo *info) {
    int w, h, stride, mw, mh, mask_stride;
    const u32 *mask = info ? wxe_bitmap_pixels(info->mask, &mw, &mh, &mask_stride) : NULL;
    const u32 *color = info ? wxe_bitmap_pixels(info->color, &w, &h, &stride) : NULL;
    // Without a color bitmap the mask has the picture below the mask.
    if (mask && !info->color && !(mh & 1)) {
        w = mw, h = mh /= 2, stride = mask_stride;
        color = mask + (size_t)h * stride;
    }
    if (!color || !mask || w != mw || h != mh || w < 1 || h < 1 ||
        w > 256 || h > 256 || (!info->icon &&
        (w > 128 || h > 128 || info->x >= (u32)w || info->y >= (u32)h))) {
        SetLastError(87);
        return 0;
    }
    Icon *i = malloc(sizeof(*i) + w * h * 4);
    if (!i) {
        SetLastError(8);
        return 0;
    }
    i->width = w;
    i->height = h;
    i->refs = 1;
    i->cursor_shape = info->icon ? 0 : (u32)w | (u32)h << 8 | info->x << 16 | info->y << 24;
    u32 alpha = 0;
    for (int y = 0; y < h; ++y)
        for (int x = 0; x < w; ++x) {
            u32 pixel = color[y * stride + x];
            alpha |= pixel >> 24;
            i->pixels[y * w + x] = pixel;
        }
    if (!alpha)
        for (int y = 0; y < h; ++y)
            for (int x = 0; x < w; ++x) {
                // A picture of two colors can also invert what is below. It shows as black.
                if (!info->color && mask[y * mask_stride + x] & i->pixels[y * w + x] & 0xffffff)
                    i->pixels[y * w + x] = 0xff000000;
                else if (!(mask[y * mask_stride + x] & 0xffffff))
                    i->pixels[y * w + x] |= 0xff000000;
            }
    return publish(i, 0);
}

uintptr_t WIN(CreateIcon, 28) CreateIcon(uintptr_t instance, int w, int h, u8 planes, u8 depth, const u8 *and, const u8 *xor) {
    (void)instance;
    if (w < 1 || h < 1 || !and || !xor) {
        SetLastError(87);
        return 0;
    }
    uintptr_t mask = CreateBitmap(w, h, 1, 1, and), color = CreateBitmap(w, h, planes, depth, xor), icon = 0;
    if (mask && color) icon = CreateIconIndirect(&(IconInfo){1, 0, 0, mask, color});
    if (mask) DeleteObject(mask);
    if (color) DeleteObject(color);
    return icon;
}

// Both planes have one bit for each pixel.
uintptr_t WIN(CreateCursor, 28) CreateCursor(uintptr_t instance, int x, int y, int w, int h, const u8 *and, const u8 *xor) {
    (void)instance;
    if (w < 1 || h < 1 || !and || !xor || x < 0 || y < 0) {
        SetLastError(87);
        return 0;
    }
    uintptr_t mask = CreateBitmap(w, h, 1, 1, and), color = CreateBitmap(w, h, 1, 1, xor), cursor = 0;
    if (mask && color) cursor = CreateIconIndirect(&(IconInfo){0, (u32)x, (u32)y, mask, color});
    if (mask) DeleteObject(mask);
    if (color) DeleteObject(color);
    return cursor;
}

// CreateBitmap copies both planes. The caller owns the returned bitmaps
// even when the source icon is shared or destroyed before either bitmap.
int WIN(GetIconInfo, 8) GetIconInfo(uintptr_t h, IconInfo *out) {
    if (!out) {
        SetLastError(87);
        return 0;
    }
    Icon *i = acquire(h);
    if (!i)
        return 0;
    u32 w = i->width, height = i->height, shape = i->cursor_shape;
    u32 stride = ((w + 15) / 16) * 2;
    u8 *bits = malloc(stride * height);
    if (!bits) {
        release(i);
        SetLastError(8);
        return 0;
    }
    __builtin_memset(bits, 0, stride * height);
    for (u32 y = 0; y < height; ++y)
        for (u32 x = 0; x < w; ++x)
            if (!(i->pixels[y * w + x] >> 24))
                bits[y * stride + x / 8] |= 128 >> (x % 8);
    uintptr_t mask = CreateBitmap(w, height, 1, 1, bits);
    free(bits);
    uintptr_t color = mask ? CreateBitmap(w, height, 1, 32, (const void *)i->pixels) : 0;
    release(i);
    if (!color) {
        if (mask)
            DeleteObject(mask);
        return 0;
    }
    *out = (IconInfo){!shape, shape ? (shape >> 16) & 255 : w / 2,
                       shape ? shape >> 24 : height / 2, mask, color};
    return 1;
}

static uintptr_t copy_cursor(uintptr_t);
uintptr_t WIN(CopyIcon, 4) CopyIcon(uintptr_t h) {
    // CopyCursor in the Windows headers calls CopyIcon.
    if ((h >> 24) == 0x5a) return copy_cursor(h);
    Icon *i = acquire(h);
    return i ? publish(i, 0) : 0;
}
int WIN(DestroyIcon, 4) DestroyIcon(uintptr_t h) {
    Slot *s = &slots[h & (SLOTS - 1)];
    lock();
    if (!h || s->handle != h) {
        unlock();
        SetLastError(1402);
        return 0;
    }
    Icon *i = s->group ? NULL : s->image;
    if (i)
        *s = (Slot){0};
    unlock();
    if (i)
        release(i);
    return 1;
}

// Copy color icon/cursor images. Resizing also scales the cursor hotspot.
static uintptr_t copy_bitmap(uintptr_t h, int w, int v, u32 flags) {
    int width, height, pitch;
    const u32 *pixels = w < 0 || v < 0 || flags & ~8u ? NULL : wxe_bitmap_pixels(h, &width, &height, &pitch);
    if (!w && pixels) w = width;
    if (!v && pixels) v = height;
    if (!pixels || !w || !v || w > 16384 || v > 16384) {
        SetLastError(87);
        return 0;
    }
    u32 *copy = malloc((size_t)w * v * 4);
    if (!copy) {
        SetLastError(8);
        return 0;
    }
    // Bitmaps are at most 16384 wide and high, so 32 bits hold the products.
    for (u32 y = 0; y < (u32)v; ++y)
        for (u32 x = 0; x < (u32)w; ++x)
            copy[(size_t)y * w + x] = pixels[(size_t)(y * height / v) * pitch + x * width / w];
    uintptr_t result = CreateBitmap(w, v, 1, 32, (const void *)copy);
    free(copy);
    if (result && (flags & 8)) DeleteObject(h);
    return result;
}
uintptr_t WIN(CopyImage, 20) CopyImage(uintptr_t h, u32 kind, int w, int v, u32 flags) {
    if (!kind) return copy_bitmap(h, w, v, flags);
    if ((kind != 1 && kind != 2) || flags & ~0x4cu || w < 0 || v < 0) {
        SetLastError(87);
        return 0;
    }
    Icon *i = acquire(h);
    if (!i) return 0;
    int cursor = kind == 2;
    if (!w) w = flags & 0x40 ? GetSystemMetrics(cursor ? 13 : 11) : (int)i->width;
    if (!v) v = flags & 0x40 ? GetSystemMetrics(cursor ? 14 : 12) : (int)i->height;
    if (cursor != !!i->cursor_shape || w <= 0 || v <= 0 ||
        w > (cursor ? 128 : 256) || v > (cursor ? 128 : 256)) {
        release(i);
        SetLastError(87);
        return 0;
    }
    if (i->width == (u32)w && i->height == (u32)v) {
        if (flags & 4) {
            release(i);
            return h;
        }
    } else {
        Icon *next = malloc(sizeof(*next) + w * v * 4);
        if (!next) {
            release(i);
            SetLastError(8);
            return 0;
        }
        next->width = w;
        next->height = v;
        next->refs = 1;
        u32 xhot = ((i->cursor_shape >> 16) & 255) * w / i->width;
        u32 yhot = (i->cursor_shape >> 24) * v / i->height;
        next->cursor_shape = cursor ? (u32)w | (u32)v << 8 | xhot << 16 | yhot << 24 : 0;
        for (int y = 0; y < v; y++)
            for (int x = 0; x < w; x++)
                next->pixels[y * w + x] = i->pixels[(y * i->height / v) * i->width + x * i->width / w];
        release(i);
        i = next;
    }
    uintptr_t result = publish(i, 0);
    if (result && (flags & 8)) DestroyIcon(h);
    return result;
}

// COMCTL32 icon lists keep their own icon references, independent of the
// caller's HICON lifetime. Hold the icon table lock only for metadata changes.
// A handle is the address of an object with the methods of IImageList. Each
// place in the table has several of them in turn, so that the handle of a
// destroyed list does not mean the next one at once.
enum { LIST_LIMIT = 64, IMAGE_LIMIT = 1024, LIST_TURNS = 64 };
typedef struct ListEntry {
    Icon *image;
    struct ListEntry *next;
} ListEntry;
typedef struct {
    uintptr_t handle;
    int width, height, count;
    u32 refs;
    ListEntry *first;
    u32 background; // CLR_NONE is stored as zero
} ImageList;
static ImageList lists[LIST_LIMIT];
static struct { const uintptr_t *methods; } list_objects[LIST_LIMIT * LIST_TURNS];
static u32 list_turns[LIST_LIMIT];

static ImageList *lookup_list(uintptr_t h) {
    uintptr_t offset = h - (uintptr_t)list_objects;
    if (offset >= sizeof list_objects || offset % sizeof *list_objects) return NULL;
    ImageList *list = &lists[offset / sizeof *list_objects % LIST_LIMIT];
    return list->handle == h ? list : NULL;
}
static ListEntry **entry_at(ImageList *list, int index) {
    ListEntry **slot = &list->first;
    while (index-- > 0)
        slot = &(*slot)->next;
    return slot;
}
static void free_entries(ListEntry *entry) {
    while (entry) {
        ListEntry *next = entry->next;
        release(entry->image);
        free(entry);
        entry = next;
    }
}
static int valid_size(int w, int h) { return w > 0 && h > 0 && w <= 256 && h <= 256; }
uintptr_t WIN(ImageList_Create, 20) ImageList_Create(int w, int h, u32 flags, int initial, int grow) {
    (void)flags;
    if (!valid_size(w, h) || initial < 0 || initial > IMAGE_LIMIT || grow < 0)
        return 0;
    uintptr_t handle = 0;
    lock();
    for (unsigned i = 0; i < LIST_LIMIT; i++) {
        if (!lists[i].handle) {
            u32 object = (list_turns[i]++ % LIST_TURNS) * LIST_LIMIT + i;
            list_objects[object].methods = wxe_image_list_methods;
            handle = (uintptr_t)&list_objects[object];
            lists[i] = (ImageList){handle, w, h, 0, 1, NULL, 0};
            break;
        }
    }
    unlock();
    return handle;
}
// Images are drawn with their transparency, the colour is only remembered.
u32 WIN(ImageList_SetBkColor, 8) ImageList_SetBkColor(uintptr_t h, u32 color) {
    lock();
    ImageList *list = lookup_list(h);
    u32 old = list ? ~list->background : UINT32_MAX;
    if (list) list->background = ~color;
    unlock();
    return old;
}
u32 WIN(ImageList_GetBkColor, 4) ImageList_GetBkColor(uintptr_t h) {
    lock();
    ImageList *list = lookup_list(h);
    u32 color = list ? ~list->background : UINT32_MAX;
    unlock();
    return color;
}
int WIN(ImageList_GetIconSize, 12) ImageList_GetIconSize(uintptr_t h, int *width, int *height) {
    if (!width || !height)
        return 0;
    lock();
    ImageList *list = lookup_list(h);
    int w = list ? list->width : 0, v = list ? list->height : 0;
    unlock();
    if (!list)
        return 0;
    *width = w;
    *height = v;
    return 1;
}
int WIN(ImageList_GetImageCount, 4) ImageList_GetImageCount(uintptr_t h) {
    lock();
    ImageList *list = lookup_list(h);
    int count = list ? list->count : 0;
    unlock();
    return count;
}
// A bitmap strip contributes one image per complete cell. Build the
// chain off-list so an allocation failure cannot leave a partial strip.
// Transparent pixels come from a key colour, a mask bitmap or, when there
// is neither, from the bitmap's own alpha channel if it carries one.
static int add_strip(uintptr_t h, uintptr_t bitmap, int keyed, u32 mask, uintptr_t mask_bitmap) {
    int w, v, width, height, pitch, mask_width = 0, mask_height = 0, mask_pitch = 0;
    if (!ImageList_GetIconSize(h, &w, &v)) return -1;
    const u32 *pixels = wxe_bitmap_pixels(bitmap, &width, &height, &pitch);
    if (!pixels || height < v || width < w || width % w || width / w > IMAGE_LIMIT) return -1;
    const u32 *hidden = mask_bitmap ? wxe_bitmap_pixels(mask_bitmap, &mask_width, &mask_height, &mask_pitch) : NULL;
    if (mask_bitmap && (!hidden || mask_width < width || mask_height < v)) return -1;
    // DDBs hold 0 or 255 throughout. Only varied alpha means transparency.
    int alpha = 0, first_alpha = pixels[0] >> 24;
    for (int y = 0; !keyed && !hidden && !alpha && y < v; ++y)
        for (int x = 0; x < width; ++x)
            alpha |= (int)(pixels[y * pitch + x] >> 24) != first_alpha;
    u32 key = mask == 0xff000000u ? pixels[0] & 0xffffffu :
        ((mask & 255) << 16) | (mask & 0xff00) | ((mask >> 16) & 255);
    ListEntry *first = NULL, **tail = &first;
    int count = width / w;
    for (int k = 0; k < count; ++k) {
        ListEntry *entry = malloc(sizeof *entry);
        Icon *i = malloc(sizeof *i + 4 * w * v);
        if (!entry || !i) {
            free(entry);
            free(i);
            free_entries(first);
            return -1;
        }
        *i = (Icon){w, v, 1, {0}};
        for (int y = 0; y < v; y++) {
            for (int x = 0; x < w; x++) {
                u32 raw = pixels[y * pitch + k * w + x], rgb = raw & 0xffffffu;
                int clear = hidden ? (hidden[y * mask_pitch + k * w + x] & 0xffffffu) != 0 : keyed && rgb == key;
                i->pixels[y * w + x] = clear ? 0 : alpha ? raw : rgb | 0xff000000u;
            }
        }
        *entry = (ListEntry){i, NULL};
        *tail = entry;
        tail = &entry->next;
    }
    int start = -1;
    lock();
    ImageList *list = lookup_list(h);
    if (list && list->width == w && list->height == v && list->count <= IMAGE_LIMIT - count) {
        start = list->count;
        *entry_at(list, start) = first;
        list->count += count;
    }
    unlock();
    if (start < 0) free_entries(first);
    return start;
}
int WIN(ImageList_AddMasked, 12) ImageList_AddMasked(uintptr_t h, uintptr_t bitmap, u32 mask) {
    return add_strip(h, bitmap, 1, mask, 0);
}
int WIN(ImageList_Add, 12) ImageList_Add(uintptr_t h, uintptr_t bitmap, uintptr_t mask) {
    return add_strip(h, bitmap, 0, 0, mask);
}

int WIN(ImageList_ReplaceIcon, 12) ImageList_ReplaceIcon(uintptr_t h, int index, uintptr_t icon) {
    int w, v;
    if (index < -1 || !ImageList_GetIconSize(h, &w, &v))
        return -1;
    Icon *i = acquire(icon);
    if (!i)
        return -1;
    if (i->width != (u32)w || i->height != (u32)v) {
        Icon *scaled = malloc(sizeof(Icon) + 4 * w * v);
        if (!scaled) {
            release(i);
            return -1;
        }
        scaled->width = w;
        scaled->height = v;
        scaled->refs = 1;
        scaled->cursor_shape = 0;
        for (int y = 0; y < v; y++)
            for (int x = 0; x < w; x++)
                scaled->pixels[y * w + x] = i->pixels[(y * i->height / v) * i->width + x * i->width / w];
        release(i);
        i = scaled;
    }
    ListEntry *node = malloc(sizeof *node);
    if (!node) {
        release(i);
        return -1;
    }
    *node = (ListEntry){i, NULL};
    int result = -1;
    lock();
    ImageList *list = lookup_list(h);
    if (list && list->width == w && list->height == v && index < list->count &&
        (index != -1 || list->count < IMAGE_LIMIT)) {
        result = index < 0 ? list->count++ : index;
        ListEntry **slot = entry_at(list, result);
        ListEntry *old = *slot;
        if (old) {
            node->next = old->next;
            old->next = NULL;
        }
        *slot = node;
        node = old;
    }
    unlock();
    free_entries(node);
    return result;
}
uintptr_t WIN(ImageList_GetIcon, 12) ImageList_GetIcon(uintptr_t h, int index, u32 flags) {
    if (flags & ~1u) // ILD_NORMAL or ILD_TRANSPARENT
        return 0;
    lock();
    ImageList *list = lookup_list(h);
    Icon *i = list && index >= 0 && index < list->count ? (*entry_at(list, index))->image : NULL;
    if (i)
        __atomic_add_fetch(&i->refs, 1, __ATOMIC_RELAXED);
    unlock();
    return i ? publish(i, 0) : 0;
}
int wxe_draw_icon(uintptr_t, int, int, int, int, uintptr_t, u32, const u32 *, u32, u32);
int WIN(DrawIconEx, 36) DrawIconEx(uintptr_t dc, int x, int y, uintptr_t h, int w, int v,
                                 u32 step, uintptr_t brush, u32 flags) {
    if (step || !(flags & 3) || (flags & ~0x1fu)) {
        SetLastError(87);
        return 0;
    }
    Icon *i = acquire(h);
    if (!i) return 0;
    if (!w) w = flags & 8 ? GetSystemMetrics(11) : (int)i->width;
    if (!v) v = flags & 8 ? GetSystemMetrics(12) : (int)i->height;
    int ok = wxe_draw_icon(dc, x, y, w, v, brush, flags & 3, i->pixels, i->width, i->height);
    release(i);
    return ok;
}
int WIN(DrawIcon, 16) DrawIcon(uintptr_t dc, int x, int y, uintptr_t h) {
    return DrawIconEx(dc, x, y, h, 0, 0, 0, 0, 3 | 8);
}
int WIN(ImageList_Draw, 24) ImageList_Draw(uintptr_t list, int index, uintptr_t dc,
                                          int x, int y, u32 style) {
    uintptr_t h = ImageList_GetIcon(list, index, style);
    if (!h) return 0;
    int ok = DrawIconEx(dc, x, y, h, 0, 0, 0, 0, 3);
    DestroyIcon(h);
    return ok;
}
int WIN(ImageList_Remove, 8) ImageList_Remove(uintptr_t h, int index) {
    lock();
    ImageList *list = lookup_list(h);
    if (!list || index < -1 || index >= list->count) {
        unlock();
        return 0;
    }
    ListEntry **slot = entry_at(list, index);
    ListEntry *old = *slot;
    if (index < 0) {
        list->count = 0;
        *slot = NULL;
    } else {
        list->count--;
        *slot = old->next;
        old->next = NULL;
    }
    unlock();
    free_entries(old);
    return 1;
}
static int reset_list(uintptr_t h, int width, int height) {
    lock();
    ImageList *list = lookup_list(h);
    ListEntry *old = list ? list->first : NULL;
    if (list)
        *list = (ImageList){width ? h : 0, width, height, 0, list->refs, NULL, 0};
    unlock();
    free_entries(old);
    return list != NULL;
}
int WIN(ImageList_SetIconSize, 12) ImageList_SetIconSize(uintptr_t h, int w, int v) {
    return valid_size(w, v) && reset_list(h, w, v);
}
u32 wxe_image_list_refer(uintptr_t h, int change) {
    lock();
    ImageList *list = lookup_list(h);
    u32 refs = list ? list->refs += (u32)change : 0;
    unlock();
    if (list && !refs) reset_list(h, 0, 0);
    return refs;
}
int WIN(ImageList_Destroy, 4) ImageList_Destroy(uintptr_t h) {
    lock();
    int found = lookup_list(h) != NULL;
    unlock();
    if (found) wxe_image_list_refer(h, -1);
    return found;
}

// BITMAPINFOHEADER with a bottom-up color bitmap followed by the AND
// bitmap. A nonzero alpha plane takes precedence over the legacy mask.
static Icon *decode_pixels(const u8 *p, u32 n, u32 w, u32 h, u32 sw, u32 sh,
                           int bitmap, u32 bits_offset, const u8 *separate_bits) {
    if (!bitmap && n >= 8 && dword(p) == 0x474e5089) {
        u32 pw, ph, *pixels;
        if (wxe_png(p, n, 256, &pw, &ph, &pixels))
            goto invalid;
        if (pw != sw || ph != sh) {
            free(pixels);
            goto invalid;
        }
        Icon *icon = malloc(sizeof *icon + 4 * w * h);
        if (!icon) {
            free(pixels);
            SetLastError(8);
            return NULL;
        }
        icon->width = w;
        icon->height = h;
        icon->refs = 1;
        icon->cursor_shape = 0;
        for (u32 y = 0; y < h; ++y)
            for (u32 x = 0; x < w; ++x)
                icon->pixels[y * w + x] = pixels[(y * ph / h) * pw + x * pw / w];
        free(pixels);
        return icon;
    }
    if (n < 40 || dword(p) != 40 || dword(p + 4) != sw || (!bitmap && dword(p + 8) != sh * 2) || word(p + 12) != 1 ||
        dword(p + 16))
        goto invalid;
    u32 bits = word(p + 14), colors = dword(p + 32);
    if (bits == 1 || bits == 4 || bits == 8) {
        if (colors > (1u << bits))
            goto invalid;
        if (!colors)
            colors = 1u << bits;
    } else if (colors || (bits != 24 && bits != 32)) {
        goto invalid;
    }
    u32 offset = 40 + colors * 4;
    if (bits_offset) {
        if (bits_offset < offset || bits_offset > n)
            goto invalid;
        offset = bits_offset;
    }
    // Icon directory limits each dimension to 256. BMP input is bounded
    // to 8192 per dimension and 16 MiB of source data before decoding.
    u32 stride = ((sw * bits + 31) / 32) * 4, mask_stride = ((sw + 31) / 32) * 4;
    if (!separate_bits && (offset > n || stride * sh > n - offset))
        goto invalid;
    const u8 *bottom = separate_bits ? separate_bits : p + offset, *mask = bottom + stride * sh;
    u32 alpha = 0;
    if (!bitmap && bits == 32)
        for (u32 j = 3; j < stride * sh; j += 4)
            alpha |= bottom[j];
    if (!bitmap && !alpha && offset + (stride + mask_stride) * sh > n)
        goto invalid;
    Icon *i = malloc(sizeof(Icon) + 4 * w * h);
    if (!i) {
        SetLastError(8);
        return NULL;
    }
    i->width = w;
    i->height = h;
    i->refs = 1;
    i->cursor_shape = 0;
    for (u32 y = 0; y < h; y++) {
        u32 row = y * sh / h;
        if (!bitmap || !(dword(p + 8) >> 31))
            row = sh - 1 - row;
        for (u32 x = 0; x < w; x++) {
            u32 col = x * sw / w;
            const u8 *src = bottom + row * stride;
            if (colors) {
                // Packed DIB samples start at the high bit of each byte.
                u32 bit = col * bits;
                u32 index = (src[bit / 8] >> (8 - bits - bit % 8)) & ((1u << bits) - 1);
                if (index >= colors) {
                    free(i);
                    goto invalid;
                }
                src = p + 40 + 4 * index;
            } else {
                src += col * (bits / 8);
            }
            u32 a = bitmap ? 255 : alpha ? src[3] : (mask[row * mask_stride + col / 8] & (128 >> (col % 8)) ? 0 : 255);
            i->pixels[y * w + x] = a << 24 | src[2] << 16 | word(src);
        }
    }
    return i;
invalid:
    SetLastError(13);
    return NULL;
}
static Icon *decode(const u8 *p, u32 n, u32 w, u32 h, u32 sw, u32 sh, int bitmap, u32 bits_offset) {
    return decode_pixels(p, n, w, h, sw, sh, bitmap, bits_offset, NULL);
}

uintptr_t wxe_icon_from_bits(const uint8_t *bits, u32 size, u32 width, u32 height, u32 w, u32 h,
                             int cursor, u32 x, u32 y) {
    Icon *i = decode(bits, size, w, h, width, height, 0, 0);
    if (!i) return 0;
    if (cursor) i->cursor_shape = w | h << 8 | (x * w / width) << 16 | (y * h / height) << 24;
    return publish(i, 0);
}

// One image of an icon file in its own size, for the imaging component.
int wxe_icon_image(const uint8_t *bits, u32 size, u32 width, u32 height, u32 **pixels) {
    Icon *i = decode(bits, size, width, height, width, height, 0, 0);
    if (!i) return GetLastError() == 8 ? 3 : 13;
    *pixels = malloc((size_t)width * height * 4);
    for (u32 n = 0; *pixels && n < width * height; ++n) (*pixels)[n] = i->pixels[n];
    free(i);
    return *pixels ? 0 : 3;
}

#include "stock_icons.h"

static uintptr_t load(uintptr_t module, const u16 *key, u32 w, u32 h, u32 flags) {
    uintptr_t stock = (uintptr_t)key;
    if (!module && !(flags & ~0x8040u) && stock >= STOCK_FIRST && stock <= STOCK_LAST && w <= 256 && h <= 256) {
        if (!w) w = GetSystemMetrics(11);
        if (!h) h = GetSystemMetrics(12);
        lock();
        uintptr_t previous = (flags & 0x8000) ? shared(stock, w, h) : 0;
        unlock();
        if (previous) return previous;
        Icon *icon = stock_icon((u32)stock, w, h);
        return icon ? publish(icon, (flags & 0x8000) ? stock : 0) : 0;
    }
    if (!module || (flags & ~0x8040u)) {
        SetLastError(50);
        return 0;
    }
    if (!key || w > 256 || h > 256) {
        SetLastError(87);
        return 0;
    }
    Resource *group = FindResourceW(module, key, (const u16 *)14);
    if (!group)
        return 0;
    if (group->length < 6) {
        SetLastError(13);
        return 0;
    }
    const u8 *g = (const u8 *)group->address;
    u32 count = word(g + 4);
    if (dword(g) != 0x10000 || !count || count > (group->length - 6) / 14) {
        SetLastError(13);
        return 0;
    }
    if (!w)
        w = flags & 64 ? GetSystemMetrics(11) : (g[6] ? g[6] : 256);
    if (!h)
        h = flags & 64 ? GetSystemMetrics(12) : (g[7] ? g[7] : 256);
    if (!w || !h || w > 256 || h > 256) {
        SetLastError(87);
        return 0;
    }
    if (flags & 0x8000) {
        lock();
        uintptr_t previous = shared(group->address, w, h);
        unlock();
        if (previous)
            return previous;
    }
    const u8 *best = NULL;
    u32 score = UINT32_MAX, sw = 0, sh = 0;
    for (u32 k = 0; k < count; k++) {
        const u8 *e = g + 6 + 14 * k;
        u32 x = e[0] ? e[0] : 256, y = e[1] ? e[1] : 256;
        u32 depth = word(e + 6);
        if (!word(e + 12) || (depth && depth != 1 && depth != 4 && depth != 8 && depth != 24 && depth != 32))
            continue;
        u32 diff = (x > w ? x - w : w - x) + (y > h ? y - h : h - y);
        u32 rank = (x < w || y < h ? 1024 : 0) + diff * 2 + (depth != 32);
        if (rank < score) {
            score = rank;
            best = e;
            sw = x;
            sh = y;
        }
    }
    if (!best) {
        SetLastError(50);
        return 0;
    }
    Resource *data = FindResourceW(module, (const u16 *)(uintptr_t)word(best + 12), (const u16 *)3);
    if (!data || data->length != dword(best + 8)) {
        SetLastError(13);
        return 0;
    }
    Icon *i = decode((const u8 *)data->address, data->length, w, h, sw, sh, 0, 0);
    return i ? publish(i, (flags & 0x8000) ? group->address : 0) : 0;
}
#include "resource_cursor.h"
#ifndef _M_IX86
__declspec(dllexport)
#endif
u32 __stdcall LoadIconWithScaleDown(uintptr_t module, const u16 *name, int w, int h, uintptr_t *out) {
    if (!out)
        return 0x80070057u;
    *out = 0;
    if (!name || w <= 0 || h <= 0)
        return 0x80070057u;
    // load() prefers a source at least as large as the requested dimensions.
    *out = load(module, name, w, h, 0);
    if (*out)
        return 0;
    u32 error = GetLastError();
    return error ? 0x80070000u | (error & 0xffffu) : 0x80004005u;
}

#ifdef _M_IX86
#include "bitmap32.h"
#endif
#include "image_file.h"
#include "extract_icon.h"
uintptr_t WIN(LoadCursorW, 8) LoadCursorW(uintptr_t, const u16 *);
uintptr_t WIN(LoadImageW, 24) LoadImageW(uintptr_t module, const u16 *name, u32 kind, int w, int h, u32 flags) {
    if ((kind == 1 || kind == 2) && (flags & 0x10))
        return load_image_file(name, kind == 2, w, h, flags);
    if (!module && kind == 0 && (uintptr_t)name == 32759 && !w && !h && !flags) {
        extern uintptr_t wxe_checkbox_bitmap(void);
        return wxe_checkbox_bitmap();
    }
#ifdef _M_IX86
    if (kind == 0)
        return load_bitmap(module, name, w, h, flags);
#else
    // Embedded bitmap with optional LR_CREATEDIBSECTION, LR_LOADTRANSPARENT and LR_LOADMAP3DCOLORS.
    if (kind == 0 && !(flags & ~0x3020u)) {
        extern uintptr_t wxe_resource_bitmap(const u8 *, size_t, int, int, unsigned);
        Resource *r = FindResourceW(module, name, (const u16 *)2);
        if (!r)
            return 0;
        uintptr_t bitmap = wxe_resource_bitmap((const u8 *)r->address, r->length, w, h, flags);
        if (!bitmap)
            SetLastError(13);
        return bitmap;
    }
#endif
    if (kind == 2 && !(flags & ~0x8040u) && w >= 0 && h >= 0)
        return module ? load_cursor(module, name, w, h, flags) : LoadCursorW(0, name);
    if (kind != 1) {
        SetLastError(50);
        return 0;
    }
    return load(module, name, w, h, flags);
}
uintptr_t WIN(LoadImageA, 24) LoadImageA(uintptr_t module, const char *name, u32 kind, int w, int h, u32 flags) {
    u16 label[256];
    if ((uintptr_t)name > 65535 && !MultiByteToWideChar(0, 0, name, -1, label, 256))
        return 0;
    return LoadImageW(module, (uintptr_t)name > 65535 ? label : (const u16 *)name, kind, w, h, flags);
}
// Each call returns an independently owned bitmap at the resource's natural size.
uintptr_t WIN(LoadBitmapW, 8) LoadBitmapW(uintptr_t module, const u16 *name) {
    return LoadImageW(module, name, 0, 0, 0, 0);
}
uintptr_t WIN(LoadBitmapA, 8) LoadBitmapA(uintptr_t module, const char *name) {
    return LoadImageA(module, name, 0, 0, 0, 0);
}
uintptr_t WIN(LoadIconW, 8) LoadIconW(uintptr_t module, const u16 *key) { return load(module, key, 0, 0, 0x8040); }
uintptr_t WIN(LoadIconA, 8) LoadIconA(uintptr_t module, const char *key) {
    return LoadImageA(module, key, 1, 0, 0, 0x8040);
}

#ifdef _M_IX86
int WIN(GdipCreateBitmapFromHICON, 8) GdipCreateBitmapFromHICON(u32 handle, void **out) {
    if (!out)
        return 2;
    *out = NULL;
    Icon *i = acquire(handle);
    if (!i)
        return 2;
    int status = gdip_copy_argb(i->pixels, i->width, i->height, out);
    release(i);
    return status;
}

static int send_icon(uintptr_t window, u32 w, u32 h, const u32 *pixels) {
    return wxe_call(0x14e, window, w, h, U(pixels));
}
#else
#define send_icon WxeWindowIcon
#endif

static int display_icon(uintptr_t window, uintptr_t handle) {
    if (!handle)
        return send_icon(window, 0, 0, NULL);
    Icon *i = acquire(handle);
    if (!i)
        return 0;
    u32 w = i->width, h = i->height;
    u32 *pixels = i->pixels;
    if (w > 128 || h > 128) {
        u32 edge = w > h ? w : h;
        w = (w * 128 + edge - 1) / edge;
        h = (h * 128 + edge - 1) / edge;
        pixels = malloc(w * h * 4);
        if (!pixels) {
            release(i);
            SetLastError(8);
            return 0;
        }
        for (u32 y = 0; y < h; y++)
            for (u32 x = 0; x < w; x++)
                pixels[y * w + x] = i->pixels[(y * i->height / h) * i->width + x * i->width / w];
    }
    int ok = send_icon(window, w, h, pixels);
    if (pixels != i->pixels)
        free(pixels);
    release(i);
    return ok;
}
// The first icon in the file of the program, for main windows without one.
// The Dock would show a general picture otherwise.
typedef int(__stdcall *EachName)(uintptr_t, const u16 *, const u16 *, intptr_t);
DISPATCH_IMPORT int __stdcall EnumResourceNamesW(uintptr_t, const u16 *, EachName, intptr_t);
DISPATCH_IMPORT uintptr_t __stdcall GetModuleHandleW(const u16 *);
static int __stdcall first_icon(uintptr_t module, const u16 *type, const u16 *name, intptr_t found) {
    (void)type;
    *(uintptr_t *)found = LoadIconW(module, name);
    return 0;
}
static uintptr_t program_icon(void) {
    const u32 error = GetLastError(); // creating a window does not report this search
    uintptr_t icon = 0;
    EnumResourceNamesW(GetModuleHandleW(NULL), (const u16 *)14, first_icon, (intptr_t)&icon);
    SetLastError(error);
    return icon;
}
// A task belongs to the native window host. It need not have an HICON.
#ifndef _M_IX86
DISPATCH_IMPORT int WxeWindowProgress(uintptr_t, u32, u32);
#endif
u32 wxe_task_progress(uintptr_t hwnd, int state, unsigned value) {
    if (!hwnd) return 0x80070578u;
#ifdef _M_IX86
    int ok = wxe_call(0x16d, hwnd, (u32)state, value, 0);
#else
    int ok = WxeWindowProgress(hwnd, (u32)state, value);
#endif
    return ok ? 0 : 0x80070578u;
}

#ifndef _M_IX86
int wxe_show_icon(uintptr_t window, uintptr_t icon) {
    // Message-only helpers cannot replace the top-level surface artwork.
    return WxeWindowClassAtom(window, 0) && display_icon(window, icon);
}
// The icon that a new window shows, 0 for none.
uintptr_t wxe_bind_icon(uintptr_t window, uintptr_t icon, int main_window) {
    if (!icon && main_window && WxeWindowClassAtom(window, 0)) icon = program_icon();
    return icon && wxe_show_icon(window, icon) ? icon : 0;
}
DISPATCH_IMPORT int WxeControlPixels(uintptr_t, u32, u32, const u32 *);
// Static controls show a copy of the image. The size is reported for controls that adapt to it.
int wxe_present_icon(uintptr_t child, uintptr_t handle, int *width, int *height) {
    Icon *image = acquire(handle);
    if (!image) return 0;
    int ok = WxeControlPixels(child, image->width, image->height, image->pixels);
    *width = (int)image->width;
    *height = (int)image->height;
    release(image);
    return ok;
}
#else
// Dialog icon resources are shared HICONs. Transfer a copy of the
// decoded pixels while holding a reference to the source image.
int wxe_present_icon(u32 child, u32 handle) {
    u32 blank = 0;
    if (!handle) return wxe_call(0x160, child, 1, 1, U(&blank));
    Icon *image = acquire(handle);
    if (!image) return 0;
    int ok = wxe_call(0x160, child, image->width, image->height, U(image->pixels));
    release(image);
    return ok;
}
void wxe_static_icon(u32 child, u32 instance, u32 id) {
    extern u32 wxe_image_message(u32, u32, u32, int, int);
    u32 handle = LoadIconW(instance, (const u16 *)(uintptr_t)id);
    if (handle) wxe_image_message(child, 0x172, handle, 1, 1);
}
static u32 owner, class_icon, window_icons[2];
u32 __stdcall GetWindow(u32, u32);
u32 __stdcall GetWindowLongW(u32, int);
void bind_class_icon(u32 window, u32 icon) {
    // No owner, not WS_EX_TOOLWINDOW.
    if (!icon && !GetWindow(window, 4) && !(GetWindowLongW(window, -20) & 0x80)) icon = program_icon();
    owner = window;
    window_icons[0] = window_icons[1] = 0;
    class_icon = icon && display_icon(window, icon) ? icon : 0;
}
int icon_message(u32 window, u32 message, u32 kind, u32 handle) {
    if (!window || window != owner)
        return 0;
    if (kind == 2 && message == 0x7f)
        kind = 0;
    if (kind > 1)
        return 0;
    u32 previous = window_icons[kind];
    if (message == 0x80) {
        u32 big = kind ? handle : window_icons[1];
        u32 small = kind ? window_icons[0] : handle;
        if (handle) {
            Icon *check = acquire(handle);
            if (!check)
                return 0;
            release(check);
        }
        if (!display_icon(window, big ? big : (small ? small : class_icon)))
            return 0;
        window_icons[kind] = handle;
    }
    return previous;
}
#endif

// The native compositor's arrow is a shared system cursor. A NULL
// SetCursor request hides it. Unavailable shapes fail explicitly.
#include "system_cursors.h"
enum { ARROW = 0x5a007f00 };
static uintptr_t cursor = ARROW;
uintptr_t WIN(LoadCursorW, 8) LoadCursorW(uintptr_t module, const u16 *key) {
    if (!module && (uintptr_t)key == 32512)
        return ARROW;
    uintptr_t system = module || (uintptr_t)key >> 16 ? 0 : system_cursor((uintptr_t)key);
    if (system) return system;
    if (module) return load_cursor(module, key, 0, 0, 0x8040);
    SetLastError(1814);
    return 0;
}
uintptr_t WIN(LoadCursorA, 8) LoadCursorA(uintptr_t module, const char *key) {
    return LoadImageA(module, key, 2, 0, 0, 0x8040);
}
uintptr_t WIN(GetCursor, 0) GetCursor(void) { return __atomic_load_n(&cursor, __ATOMIC_RELAXED); }
// The WXE desktop has one pointer per process. Visibility requires both
// a selected cursor and a nonnegative display count.
static int display_count;
static u8 cursor_busy;
static void cursor_lock(void) {
    while (__atomic_test_and_set(&cursor_busy, __ATOMIC_ACQUIRE))
        __asm__ volatile("pause");
}
#ifdef _M_X64
// Every return to a visible pointer ends the previous virtual position.
// Read this under the cursor lock, outside the window lock.
static u32 hidden_epoch = 1;
u32 wxe_hidden_epoch(void) {
    cursor_lock();
    u32 epoch = display_count < 0 || !GetCursor() ? hidden_epoch : 0;
    __atomic_clear(&cursor_busy, __ATOMIC_RELEASE);
    return epoch;
}
#endif
DISPATCH_IMPORT int __stdcall GetCursorPos(int *);
typedef struct {
    u32 size, flags;
    uintptr_t cursor;
    int position[2];
} CursorInfo;
int WIN(GetCursorInfo, 4) GetCursorInfo(CursorInfo *info) {
    if (!info || info->size != sizeof(*info)) {
        SetLastError(87);
        return 0;
    }
    if (!GetCursorPos(info->position)) return 0;
    cursor_lock();
    info->cursor = GetCursor();
    info->flags = info->cursor && display_count >= 0;
    __atomic_clear(&cursor_busy, __ATOMIC_RELEASE);
    return 1;
}
// The native compositor provides one immutable arrow shape. Copies own
// handle lifetime independently of both that shared resource and each other.
static uintptr_t cursor_copies[64];
static u32 cursor_serial;
static int valid_cursor(uintptr_t h) {
    return h == ARROW || (h && cursor_copies[h & 63] == h);
}
static uintptr_t copy_cursor(uintptr_t h) {
    cursor_lock();
    int valid = valid_cursor(h);
    uintptr_t copy = 0;
    for (unsigned i = 0; valid && i < 64; ++i) {
        if (cursor_copies[i]) continue;
        copy = 0x5a800000 | ((++cursor_serial & 0x1ffff) << 6) | i;
        cursor_copies[i] = copy;
        break;
    }
    __atomic_clear(&cursor_busy, __ATOMIC_RELEASE);
    if (!copy) SetLastError(valid ? 8 : 1403);
    return copy;
}
int WIN(DestroyCursor, 4) DestroyCursor(uintptr_t h) {
    cursor_lock();
    if ((h >> 24) == 0x59) {
        Icon *i = acquire(h);
        int valid = i && i->cursor_shape && h != GetCursor();
        if (i) release(i);
        int ok = valid && DestroyIcon(h);
        __atomic_clear(&cursor_busy, __ATOMIC_RELEASE);
        if (!ok) SetLastError(1403);
        return ok;
    }
    int ok = valid_cursor(h);
    if (ok && h != ARROW) {
        if (h == GetCursor()) ok = 0;
        else cursor_copies[h & 63] = 0;
    }
    __atomic_clear(&cursor_busy, __ATOMIC_RELEASE);
    if (!ok) SetLastError(1403);
    return ok;
}
static int set_pointer(u32 mode, u32 shape, const u32 *pixels) {
#ifdef _M_IX86
    return wxe_call(0x150, mode, shape, U(pixels), 0);
#else
    return WxeSetCursorVisible(mode, shape, pixels);
#endif
}
// Set while the native pointer is hidden and reports relative motion. With 2,
// DirectInput owns it and no cursor of the program brings it back.
static int pointer_captured;
#ifdef _M_X64
DISPATCH_IMPORT uintptr_t GetForegroundWindow(void);
static uintptr_t capture_window;
DISPATCH_IMPORT u32 GetCurrentThreadId(void);
static u32 hidden_owner;
// Unlike ClipCursor, an unclipped recenter loop must establish its intent
// again after focus returns.
enum { HIDDEN_RAW = 3 };

// The compositor releases the native pointer when focus leaves. The PE
// may have released its clip or selected a visible cursor in the meantime.
void wxe_resume_pointer(uintptr_t window) {
    cursor_lock();
    if (window && pointer_captured && pointer_captured != HIDDEN_RAW && capture_window == window && GetForegroundWindow() == window)
        set_pointer(3, 0, NULL);
    __atomic_clear(&cursor_busy, __ATOMIC_RELEASE);
}
#endif
static int cursor_visible(uintptr_t handle) {
    // Programs repeat SetCursor(NULL) on every motion. That keeps the lock.
    if (pointer_captured == 2 || (!handle && pointer_captured)) return 1;
    pointer_captured = 0;
    if ((handle >> 24) == 0x59) {
        Icon *i = acquire(handle);
        if (!i) return 0;
        int ok = i->cursor_shape && set_pointer(2, i->cursor_shape, i->pixels);
        release(i);
        return ok;
    }
    return set_pointer(!!handle, 0, NULL);
}
#ifdef _M_X64
// A zero window only releases an obsolete request. Reacquisition
// always needs a new recenter from the owning foreground thread.
void wxe_sync_hidden(uintptr_t window, u32 epoch) {
    cursor_lock();
    uintptr_t request = wxe_raw_request();
    if (pointer_captured == HIDDEN_RAW && request != capture_window) {
        if (GetForegroundWindow() != capture_window) {
            pointer_captured = 0; // the compositor released it on blur
        } else if (hidden_owner == GetCurrentThreadId()) {
            pointer_captured = 0;
            if (!cursor_visible(display_count < 0 ? 0 : GetCursor())) pointer_captured = HIDDEN_RAW;
        }
    }
    if (window && request == window && !pointer_captured && hidden_epoch == epoch &&
        (display_count < 0 || !GetCursor()) && GetForegroundWindow() == window && set_pointer(3, 0, NULL)) {
        pointer_captured = HIDDEN_RAW;
        capture_window = window;
        hidden_owner = GetCurrentThreadId();
    }
    __atomic_clear(&cursor_busy, __ATOMIC_RELEASE);
}
#endif
// Relative motion for a program that hides, clips and recenters its pointer.
// A visible pointer stays where the user has it, except for `on` 2.
int wxe_capture_pointer(int on) {
    cursor_lock();
    uintptr_t shown = display_count < 0 ? 0 : GetCursor();
    int ok = 1;
    if (on) {
#ifdef _M_X64
        uintptr_t window = GetForegroundWindow();
#endif
        ok = (!shown || on == 2) && set_pointer(3, 0, NULL);
        pointer_captured = ok ? on : 0;
#ifdef _M_X64
        capture_window = ok && GetForegroundWindow() == window ? window : 0;
#endif
    } else if (pointer_captured) {
        int owned = pointer_captured;
        pointer_captured = 0;
        ok = cursor_visible(shown);
        if (!ok) pointer_captured = owned;
    }
    __atomic_clear(&cursor_busy, __ATOMIC_RELEASE);
    return ok;
}
int WIN(ShowCursor, 4) ShowCursor(int show) {
    cursor_lock();
    int previous = display_count;
    int count = (int)((u32)previous + (show ? 1u : ~0u));
    display_count = count;
#ifdef _M_X64
    if (count == 0 && previous < 0 && GetCursor()) ++hidden_epoch;
#endif
    if ((count < 0) != (previous < 0) && GetCursor())
        cursor_visible(count >= 0 ? GetCursor() : 0);
    __atomic_clear(&cursor_busy, __ATOMIC_RELEASE);
    return count;
}
uintptr_t WIN(SetCursor, 4) SetCursor(uintptr_t handle) {
    cursor_lock();
    int valid = !handle || valid_cursor(handle);
    if ((handle >> 24) == 0x59) {
        Icon *i = acquire(handle);
        valid = i && i->cursor_shape;
        if (i) release(i);
    }
    if (!valid) {
        __atomic_clear(&cursor_busy, __ATOMIC_RELEASE);
        SetLastError(1403);
        return 0;
    }
    uintptr_t old = 0;
    if (display_count < 0 || cursor_visible(handle))
        old = __atomic_exchange_n(&cursor, handle, __ATOMIC_RELAXED);
#ifdef _M_X64
    if (!old && handle && display_count >= 0 && GetCursor()) ++hidden_epoch;
#endif
    __atomic_clear(&cursor_busy, __ATOMIC_RELEASE);
    return old;
}

#include "notify.h"

// Draws an image of a list grey and half transparent, for a disabled button.
int __stdcall wxe_draw_faded(uintptr_t list_handle, int index, uintptr_t dc, int x, int y) {
    lock();
    ImageList *list = lookup_list(list_handle);
    Icon *from = list && index >= 0 && index < list->count ? (*entry_at(list, index))->image : NULL;
    if (from) __atomic_add_fetch(&from->refs, 1, __ATOMIC_RELAXED);
    unlock();
    if (!from) return 0;
    const u32 w = from->width, h = from->height;
    u32 *pixels = malloc((size_t)w * h * 4);
    int ok = 0;
    if (pixels) {
        for (u32 i = 0; i < w * h; ++i) {
            const u32 p = from->pixels[i], grey = ((p >> 16 & 255) * 77 + (p >> 8 & 255) * 151 + (p & 255) * 28) >> 8;
            pixels[i] = (p >> 24) * 2 / 5 << 24 | grey * 0x10101;
        }
        ok = wxe_draw_icon(dc, x, y, (int)w, (int)h, 0, 3, pixels, w, h);
        free(pixels);
    }
    release(from);
    return ok;
}

#ifdef _M_X64
u32 wxe_icon_count(void) {
    u32 count = 0;
    lock();
    for (unsigned i = 0; i < SLOTS; ++i) count += slots[i].handle != 0;
    unlock();
    cursor_lock();
    for (unsigned i = 0; i < 64; ++i) count += cursor_copies[i] != 0;
    __atomic_clear(&cursor_busy, __ATOMIC_RELEASE);
    return count;
}
#endif
