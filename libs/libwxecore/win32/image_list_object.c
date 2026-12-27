// SPDX-License-Identifier: MIT
// IImageList for PE32 and PE32+: the image list functions as methods.
#include "dispatcher.h"
#include "image_list_object.h"
#ifdef _M_IX86
#define API __stdcall
#else
#define API
#endif
typedef uintptr_t Handle;
typedef struct { int left, top, right, bottom; } Rect;
typedef struct {
    u32 size;
    Handle list;
    int index;
    Handle dc;
    int x, y, w, h, from_x, from_y;
    u32 back, front, style;
    // raster operation, state, frame and effect follow
} DrawParams;
enum { NOT_DONE = 0x80004001u, NO_INTERFACE = 0x80004002u, POINTER = 0x80004003u, FAILED = 0x80004005u, ARGUMENT = 0x80070057u };

int API ImageList_Add(Handle, Handle, Handle);
int API ImageList_AddMasked(Handle, Handle, u32);
int API ImageList_ReplaceIcon(Handle, int, Handle);
int API ImageList_Remove(Handle, int);
int API ImageList_GetIconSize(Handle, int *, int *);
int API ImageList_SetIconSize(Handle, int, int);
int API ImageList_GetImageCount(Handle);
Handle API ImageList_GetIcon(Handle, int, u32);
u32 API ImageList_SetBkColor(Handle, u32);
u32 API ImageList_GetBkColor(Handle);
int API DrawIconEx(Handle, int, int, Handle, int, int, u32, Handle, u32);
int API DestroyIcon(Handle);

static u32 done(int ok) { return ok ? 0 : FAILED; }
static int exists(Handle list, int index) { return index >= 0 && index < ImageList_GetImageCount(list); }

static u32 __stdcall query(Handle list, const u32 *id, Handle *out) {
    if (!out) return POINTER;
    *out = 0;
    if (!id) return ARGUMENT;
    int unknown = id[0] == 0 && id[1] == 0 && id[2] == 0xc0 && id[3] == 0x46000000;
    int images = id[0] == 0x46eb5926 && id[1] == 0x4017582e && id[2] == 0x98e8df9f && id[3] == 0x5009aa8d;
    if (!unknown && !images) return NO_INTERFACE;
    wxe_image_list_refer(list, 1);
    *out = list;
    return 0;
}
static u32 __stdcall add_reference(Handle list) { return wxe_image_list_refer(list, 1); }
static u32 __stdcall release_reference(Handle list) { return wxe_image_list_refer(list, -1); }
static u32 __stdcall add(Handle list, Handle bitmap, Handle mask, int *index) {
    if (!index) return POINTER;
    return done((*index = ImageList_Add(list, bitmap, mask)) >= 0);
}
static u32 __stdcall replace_icon(Handle list, int at, Handle icon, int *index) {
    if (!index) return POINTER;
    return done((*index = ImageList_ReplaceIcon(list, at, icon)) >= 0);
}
static u32 __stdcall add_masked(Handle list, Handle bitmap, u32 mask, int *index) {
    if (!index) return POINTER;
    return done((*index = ImageList_AddMasked(list, bitmap, mask)) >= 0);
}
static u32 __stdcall draw(Handle list, const DrawParams *p) {
    if (!p) return POINTER;
    if (p->size < sizeof *p || !exists(list, p->index)) return ARGUMENT;
    if (p->from_x || p->from_y || p->style & ~1u) return NOT_DONE; // parts and blends
    Handle icon = ImageList_GetIcon(list, p->index, p->style);
    int ok = icon && DrawIconEx(p->dc, p->x, p->y, icon, p->w, p->h, 0, 0, 3);
    if (icon) DestroyIcon(icon);
    return done(ok);
}
static u32 __stdcall remove_image(Handle list, int index) { return done(ImageList_Remove(list, index)); }
static u32 __stdcall get_icon(Handle list, int index, u32 flags, Handle *out) {
    if (!out) return POINTER;
    *out = 0;
    if (!exists(list, index)) return ARGUMENT;
    if (flags & ~1u) return NOT_DONE;
    return done((*out = ImageList_GetIcon(list, index, flags)) != 0);
}
static u32 __stdcall image_rect(Handle list, int index, Rect *out) {
    int w, h;
    if (!out) return POINTER;
    if (!exists(list, index) || !ImageList_GetIconSize(list, &w, &h)) return ARGUMENT;
    *out = (Rect){index * w, 0, (index + 1) * w, h};
    return 0;
}
static u32 __stdcall get_size(Handle list, int *w, int *h) {
    return !w || !h ? POINTER : done(ImageList_GetIconSize(list, w, h));
}
static u32 __stdcall set_size(Handle list, int w, int h) { return done(ImageList_SetIconSize(list, w, h)); }
static u32 __stdcall get_count(Handle list, int *count) {
    if (!count) return POINTER;
    *count = ImageList_GetImageCount(list);
    return 0;
}
static u32 __stdcall set_color(Handle list, u32 color, u32 *old) {
    u32 before = ImageList_SetBkColor(list, color);
    if (old) *old = before;
    return old ? 0 : POINTER;
}
static u32 __stdcall get_color(Handle list, u32 *color) {
    if (!color) return POINTER;
    *color = ImageList_GetBkColor(list);
    return 0;
}

// What anyOS lacks, by the number of arguments: PE32 methods remove them.
static u32 __stdcall lacks0(Handle list) { return (void)list, NOT_DONE; }
static u32 __stdcall lacks1(Handle list, uintptr_t a) { return (void)list, (void)a, NOT_DONE; }
static u32 __stdcall lacks2(Handle list, uintptr_t a, uintptr_t b) { return (void)list, (void)a, (void)b, NOT_DONE; }
static u32 __stdcall lacks3(Handle list, uintptr_t a, uintptr_t b, uintptr_t c) {
    return (void)list, (void)a, (void)b, (void)c, NOT_DONE;
}
static u32 __stdcall lacks4(Handle list, uintptr_t a, uintptr_t b, uintptr_t c, uintptr_t d) {
    return (void)list, (void)a, (void)b, (void)c, (void)d, NOT_DONE;
}
static u32 __stdcall lacks7(Handle list, uintptr_t a, uintptr_t b, uintptr_t c, uintptr_t d, uintptr_t e, uintptr_t f,
                            uintptr_t g) {
    return (void)list, (void)a, (void)b, (void)c, (void)d, (void)e, (void)f, (void)g, NOT_DONE;
}

#define M(f) (uintptr_t)(f)
const uintptr_t wxe_image_list_methods[] = {
    M(query), M(add_reference), M(release_reference), M(add), M(replace_icon),
    M(lacks2), // SetOverlayImage
    M(lacks3), // Replace
    M(add_masked), M(draw), M(remove_image), M(get_icon),
    M(lacks2), // GetImageInfo
    M(lacks4), // Copy
    M(lacks7), // Merge
    M(lacks2), // Clone
    M(image_rect), M(get_size), M(set_size), M(get_count),
    M(lacks1), // SetImageCount
    M(set_color), M(get_color),
    M(lacks3), // BeginDrag
    M(lacks0), // EndDrag
    M(lacks3), // DragEnter
    M(lacks1), // DragLeave
    M(lacks2), // DragMove
    M(lacks4), // SetDragCursorImage
    M(lacks1), // DragShowNolock
    M(lacks4), // GetDragImage
    M(lacks2), // GetItemFlags
    M(lacks2), // GetOverlayImage
};
