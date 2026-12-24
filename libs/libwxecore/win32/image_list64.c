// SPDX-License-Identifier: MIT
// PE32+: copies, resources and drawing of image lists.
#include "calls64.h"

Handle ImageList_Create(int, int, u32, int, int);
int ImageList_GetIconSize(Handle, int *, int *);
int ImageList_GetImageCount(Handle);
Handle ImageList_GetIcon(Handle, int, u32);
int ImageList_ReplaceIcon(Handle, int, Handle);
int ImageList_AddMasked(Handle, Handle, u32);
int ImageList_Add(Handle, Handle, Handle);
int ImageList_Destroy(Handle);
u32 ImageList_SetBkColor(Handle, u32);
u32 ImageList_GetBkColor(Handle);
int DestroyIcon(Handle);
int DrawIconEx(Handle, int, int, Handle, int, int, u32, Handle, u32);
int DeleteObject(Handle);
Handle LoadImageW(Handle, const u16 *, u32, int, int, u32);
int GetObjectW(Handle, int, void *);

EXPORT int ImageList_DrawEx(Handle list, int index, Handle dc, int x, int y, int w, int h, u32 back, u32 front, u32 style) {
    (void)back, (void)front;
    Handle icon = ImageList_GetIcon(list, index, style);
    if (!icon) return 0;
    int ok = DrawIconEx(dc, x, y, icon, w, h, 0, 0, 3);
    DestroyIcon(icon);
    return ok;
}
EXPORT Handle ImageList_Duplicate(Handle list) {
    int w, h;
    if (!ImageList_GetIconSize(list, &w, &h)) return 0;
    int n = ImageList_GetImageCount(list);
    Handle copy = ImageList_Create(w, h, 0x21, 0, 0);
    for (int i = 0; i < n && copy; ++i) {
        Handle icon = ImageList_GetIcon(list, i, 0);
        if (!icon || ImageList_ReplaceIcon(copy, -1, icon) != i) {
            ImageList_Destroy(copy);
            copy = 0;
        }
        if (icon) DestroyIcon(icon);
    }
    if (copy) ImageList_SetBkColor(copy, ImageList_GetBkColor(list));
    return copy;
}
EXPORT Handle ImageList_LoadImageW(Handle module, const u16 *name, int width, int grow, u32 mask, u32 type, u32 flags) {
    struct { int type, width, height, stride; u16 planes, bits; void *data; } info;
    if (type > 1 || width < 0) return (Handle)fail_with(87); // bitmap or icon
    Handle image = LoadImageW(module, name, type, type ? width : 0, 0, flags), list = 0;
    if (!image) return 0;
    if (type) {
        int side = width ? width : 32;
        if ((list = ImageList_Create(side, side, 0x21, 1, grow)) && ImageList_ReplaceIcon(list, -1, image) < 0) {
            ImageList_Destroy(list);
            list = 0;
        }
        DestroyIcon(image);
        return list;
    }
    if (GetObjectW(image, sizeof info, &info)) {
        int height = info.height < 0 ? -info.height : info.height;
        list = ImageList_Create(width ? width : height, height, 0x21, 1, grow);
        int first = !list ? 0 : mask == UINT32_MAX ? ImageList_Add(list, image, 0) : ImageList_AddMasked(list, image, mask);
        if (list && first < 0) {
            ImageList_Destroy(list);
            list = 0;
        }
    }
    DeleteObject(image);
    return list;
}
EXPORT int ImageList_GetImageInfo(Handle list, int index, void *info) {
    (void)index;
    return fail_with(list && info ? 50 : 87); // Images are kept one by one, not in a common bitmap.
}
EXPORT int ImageList_SetOverlayImage(Handle list, int image, int overlay) {
    (void)list, (void)image;
    return fail_with(overlay < 1 || overlay > 15 ? 87 : 50);
}
EXPORT Handle ImageList_Read(void *stream) { return (Handle)fail_with(stream ? 50 : 87); }
EXPORT int ImageList_Write(Handle list, void *stream) { return fail_with(list && stream ? 50 : 87); }
static u16 control_language;
EXPORT void InitMUILanguage(u16 language) { control_language = language; }
EXPORT u16 GetMUILanguage(void) { return control_language; }
