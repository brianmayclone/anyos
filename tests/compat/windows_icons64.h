// SPDX-License-Identifier: MIT
// Resolve by name like a Win64 delay-load import. All IMAGE resources live
// above 4 GiB, including the PNG data and group directory.
#pragma once
IMPORT void Sleep(unsigned);
#include "windows_notify.h"
static uintptr_t icon_class_proc(uintptr_t h, unsigned message, uintptr_t w, uintptr_t l) {
    (void)h;
    (void)w;
    (void)l;
    return message == 0x81;
}

static int test_icon_classes(uintptr_t user, uintptr_t module, uintptr_t icon, uintptr_t cursor, int click) {
    static const char *names[] = {"RegisterClassA", "RegisterClassW", "RegisterClassExA", "RegisterClassExW"};
    uintptr_t (*create)(unsigned, uintptr_t, const uint16_t *, unsigned, int, int, int, int,
                        uintptr_t, uintptr_t, uintptr_t, void *) = GetProcAddress(user, "CreateWindowExW");
    int (*destroy)(uintptr_t) = GetProcAddress(user, "DestroyWindow");
    int (*remove_class)(const uint16_t *, uintptr_t) = GetProcAddress(user, "UnregisterClassW");
    uintptr_t (*read_field)(uintptr_t, int) = GetProcAddress(user, "GetWindowLongPtrW");
    if (!create || !destroy || !remove_class || !read_field)
        return 0;
    for (unsigned i = 0; i < 4; ++i) {
        uint16_t (*register_class)(const void *) = GetProcAddress(user, names[i]);
        uintptr_t wc[10];
        wc[0] = i & 2 ? 80 : 3;
        wc[1] = (uintptr_t)icon_class_proc;
        wc[2] = 8ull << 32;
        wc[3] = module;
        wc[4] = icon;
        wc[5] = cursor;
        wc[6] = wc[7] = wc[9] = 0;
        wc[8] = i & 1 ? (uintptr_t)L"IconProbe" : (uintptr_t)"IconProbe";
        if (!register_class)
            return 0;
        uint16_t atom = register_class(wc);
        if (!atom || register_class(wc) || GetLastError() != 1410)
            return 0;
        // A message-only window has full class data but no artwork surface.
        uintptr_t h = create(0, atom, L"test", 0, 0, 0, 0, 0, UINTPTR_MAX - 2, 0, module, NULL);
        if (!h || read_field(h, -4) != wc[1] ||
            (!i && !tray_lifecycle(h, icon, click)) || !destroy(h) || !remove_class(L"IconProbe", module))
            return 0;
        if (i & 2) {
            wc[0] = 72;
            if (register_class(wc) || GetLastError() != 87)
                return 0;
        }
    }
    return 1;
}

static int test_icons64(void) {
    uintptr_t module = GetModuleHandleA(0), user = LoadLibraryA("user32.dll");
    uintptr_t (*icon)(uintptr_t, const uint16_t *) = GetProcAddress(user, "LoadIconW");
    uintptr_t (*ansi)(uintptr_t, const char *) = GetProcAddress(user, "LoadIconA");
    uintptr_t (*image)(uintptr_t, const uint16_t *, unsigned, int, int, unsigned) =
        GetProcAddress(user, "LoadImageW");
    uintptr_t (*copy)(uintptr_t) = GetProcAddress(user, "CopyIcon");
    int (*destroy)(uintptr_t) = GetProcAddress(user, "DestroyIcon");
    uintptr_t (*cursor)(uintptr_t, const uint16_t *) = GetProcAddress(user, "LoadCursorW");
    uintptr_t (*get_cursor)(void) = GetProcAddress(user, "GetCursor");
    uintptr_t (*set_cursor)(uintptr_t) = GetProcAddress(user, "SetCursor");
    if (module <= UINT32_MAX || !user || !icon || !ansi || !image || !copy || !destroy ||
        !cursor || !get_cursor || !set_cursor)
        return 1;
    uintptr_t png = icon(module, (const uint16_t *)101);
    uintptr_t dib = icon(module, L"APPICON");
    if (!png || !dib || png == dib || icon(module, (const uint16_t *)101) != png ||
        ansi(module, "APPICON") != dib || !destroy(dib) || icon(module, L"APPICON") != dib)
        return 2;
    if (icon(module, L"MISSING") || GetLastError() != 1814 ||
        icon(module, (const uint16_t *)303) || GetLastError() != 13 ||
        icon(module, (const uint16_t *)304) || GetLastError() != 13 ||
        image(module, L"APPICON", 1, -1, 1, 0) || GetLastError() != 87)
        return 3;
    // The icons of the system need no module
    for (uintptr_t id = 32512; id <= 32518; ++id) {
        uintptr_t stock = icon(0, (const uint16_t *)id), small = image(0, (const uint16_t *)id, 1, 16, 16, 0);
        if (!stock || icon(0, (const uint16_t *)id) != stock || !small || small == stock || !destroy(small))
            return 7;
    }
    if (icon(0, (const uint16_t *)32519))
        return 8;
    uintptr_t own = image(module, L"PNGICON", 1, 48, 48, 0);
    uintptr_t duplicate = copy(own);
    if (!own || !duplicate || duplicate == own || copy(own | (1ull << 32)) ||
        destroy(own | (1ull << 32)) || !destroy(own) || copy(own) ||
        !destroy(duplicate) || destroy(duplicate) || GetLastError() != 1402)
        return 4;
    uintptr_t arrow = cursor(0, (const uint16_t *)32512);
    if (!arrow || get_cursor() != arrow || cursor(0, (const uint16_t *)0x100007f00ull) ||
        GetLastError() != 1814 || set_cursor(dib) || GetLastError() != 1403 || get_cursor() != arrow)
        return 5;
    if (!test_icon_classes(user, module, png, arrow, 0))
        return 6;
    return 0;
}

int test_notify_click(void) {
    uintptr_t module = GetModuleHandleA(NULL), user = LoadLibraryA("user32.dll");
    uintptr_t (*icon)(uintptr_t, const uint16_t *) = GetProcAddress(user, "LoadIconW");
    return icon && test_icon_classes(user, module, icon(module, (const uint16_t *)101), 0, 1);
}

// Exercise both icon planes and the composed result on an independent DC.
static int test_icon_pixels(void) {
    uintptr_t module = GetModuleHandleA(0), user = LoadLibraryA("user32.dll");
    uintptr_t common = LoadLibraryA("comctl32.dll"), gdi = LoadLibraryA("gdi32.dll");
    uintptr_t (*load)(uintptr_t,const uint16_t *,unsigned,int,int,unsigned) =
        GetProcAddress(user, "LoadImageW");
    int (*destroy)(uintptr_t) = GetProcAddress(user, "DestroyIcon");
    int (*draw)(uintptr_t,int,int,uintptr_t,int,int,unsigned,uintptr_t,unsigned) =
        GetProcAddress(user, "DrawIconEx");
    int (*normal)(uintptr_t,int,int,uintptr_t) = GetProcAddress(user, "DrawIcon");
    uintptr_t (*list)(int,int,unsigned,int,int) = GetProcAddress(common, "ImageList_Create");
    int (*add)(uintptr_t,int,uintptr_t) = GetProcAddress(common, "ImageList_ReplaceIcon");
    int (*render)(uintptr_t,int,uintptr_t,int,int,unsigned) = GetProcAddress(common, "ImageList_Draw");
    int (*drop_list)(uintptr_t) = GetProcAddress(common, "ImageList_Destroy");
    uintptr_t (*new_dc)(uintptr_t) = GetProcAddress(gdi, "CreateCompatibleDC");
    uintptr_t (*bitmap)(uintptr_t,int,int) = GetProcAddress(gdi, "CreateCompatibleBitmap");
    uintptr_t (*select)(uintptr_t,uintptr_t) = GetProcAddress(gdi, "SelectObject");
    int (*del)(uintptr_t) = GetProcAddress(gdi, "DeleteObject");
    int (*del_dc)(uintptr_t) = GetProcAddress(gdi, "DeleteDC");
    unsigned (*pixel)(uintptr_t,int,int) = GetProcAddress(gdi, "GetPixel");
    if (!load || !destroy || !draw || !normal || !list || !add || !render || !drop_list ||
        !new_dc || !bitmap || !select || !del || !del_dc || !pixel) return 1;
    uintptr_t dc = new_dc(0), bm = bitmap(dc, 8, 8), old = select(dc,bm);
    uintptr_t icon = load(module, L"APPICON", 1, 2, 2, 0);
    uintptr_t mask = load(module, L"APPICON", 1, 1, 1, 0);
    if (!old || !icon || !mask || !draw(dc,1,1,icon,4,4,0,0,3) ||
        pixel(dc,1,1) != 0x101820 || pixel(dc,4,1) != 0xff8000 ||
        pixel(dc,1,4) != 0x00ff00 || pixel(dc,4,4) != 0x563412 || pixel(dc,5,4)) return 2;
    if (!draw(dc,-1,0,icon,0,0,0,0,3) || pixel(dc,0,0) != 0xff8000 ||
        !draw(dc,0,0,mask,0,0,0,0,3) || pixel(dc,0,0) != 0xff8000 ||
        !draw(dc,0,0,mask,0,0,0,0,1) || pixel(dc,0,0) != 0xffffff ||
        !draw(dc,0,0,icon,0,0,0,0,2) || pixel(dc,0,0) != 0x203040) return 3;
    uintptr_t icons = list(2,2,0x20,1,1);
    if (!icons || add(icons,-1,icon) || !destroy(icon) || !destroy(mask) ||
        draw(dc,0,0,icon,2,2,0,0,3) || !render(icons,0,dc,6,6,1) ||
        pixel(dc,7,7) != 0x563412 || !drop_list(icons) || render(icons,0,dc,0,0,1)) return 4;
    if (select(dc,old) != bm || !del(bm) || !del_dc(dc)) return 5;
    return 0;
}
