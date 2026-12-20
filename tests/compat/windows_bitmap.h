// SPDX-License-Identifier: MIT
// Device-dependent bitmap bytes, preferred dimensions and stretch mode.
static int test_bitmap_bits(uintptr_t gdi, uintptr_t dc) {
    typedef struct {
        int type, width, height, stride;
        uint16_t planes, depth;
        const void *bits;
    } Bitmap;
    uintptr_t (*create)(const Bitmap *) = GetProcAddress(gdi, "CreateBitmapIndirect");
    int (*read_bits)(uintptr_t,int,void *) = GetProcAddress(gdi, "GetBitmapBits");
    int (*get)(uintptr_t,int *) = GetProcAddress(gdi, "GetBitmapDimensionEx");
    int (*set)(uintptr_t,int,int,int *) = GetProcAddress(gdi, "SetBitmapDimensionEx");
    int (*mode)(uintptr_t) = GetProcAddress(gdi, "GetStretchBltMode");
    int (*change)(uintptr_t,int) = GetProcAddress(gdi, "SetStretchBltMode");
    int (*del)(uintptr_t) = GetProcAddress(gdi, "DeleteObject");
    if (!create || !read_bits || !get || !set || !mode || !change || !del) return 2471;
    static unsigned src[] = {0x11223344,0x557799aa};
    static unsigned dst[] = {0,0};
    static Bitmap image = {0,2,1,8,1,32,src};
    uintptr_t h = create(&image);
    int size[2];
    if (!h || !set(h,75,31,size) || size[0] || size[1] ||
        !get(h,size) || size[0] != 75 || size[1] != 31) return 2472;
    if (read_bits(h,5,dst) != 5 || dst[0] != src[0] || dst[1] != 0xaa ||
        read_bits(h,10,dst) != 8 || dst[1] != src[1] || !del(h)) return 2473;
    static unsigned char mono[] = {0x55,0x80,0xaa,0};
    static Bitmap mask = {0,9,2,2,1,1,mono};
    h = create(&mask);
    if (!h || read_bits(h,4,dst) != 4 || dst[0] != 0x00aa8055 || !del(h) ||
        read_bits(h,4,dst) || set(h,1,2,size)) return 2474;
    unsigned (*pen)(uintptr_t) = GetProcAddress(gdi, "GetDCPenColor");
    unsigned (*brush)(uintptr_t) = GetProcAddress(gdi, "GetDCBrushColor");
    unsigned (*put_pen)(uintptr_t,unsigned) = GetProcAddress(gdi, "SetDCPenColor");
    unsigned (*put_brush)(uintptr_t,unsigned) = GetProcAddress(gdi, "SetDCBrushColor");
    int (*origin)(uintptr_t,int *) = GetProcAddress(gdi, "GetBrushOrgEx");
    int (*move)(uintptr_t,int,int,int *) = GetProcAddress(gdi, "SetBrushOrgEx");
    int (*offset)(uintptr_t,int,int,int *) = GetProcAddress(gdi, "OffsetWindowOrgEx");
    int (*save)(uintptr_t) = GetProcAddress(gdi, "SaveDC");
    int (*restore)(uintptr_t,int) = GetProcAddress(gdi, "RestoreDC");
    if (!pen || !brush || !put_pen || !put_brush || !origin || !move || !offset ||
        !save || !restore || !save(dc) || put_pen(dc,0x457892) != 0 ||
        put_brush(dc,0xaabbcc) != 0xffffff || pen(dc) != 0x457892 || brush(dc) != 0xaabbcc)
        return 2476;
    if (!move(dc,-8,3,NULL) || !origin(dc,size) || size[0] != -8 || size[1] != 3 ||
        !offset(dc,-5,9,size) || size[0] || size[1] || !offset(dc,5,-9,size) ||
        size[0] != -5 || size[1] != 9 || !restore(dc,-1) ||
        pen(dc) || brush(dc) != 0xffffff || !origin(dc,size) || size[0] || size[1]) return 2477;
    unsigned (*palette)(uintptr_t) = GetProcAddress(gdi, "GetSystemPaletteUse");
    int (*caps)(uintptr_t,int) = GetProcAddress(gdi, "GetDeviceCaps");
    if (!palette || !caps || caps(dc,12) != 32 || (caps(dc,38) & 0x100) ||
        palette(dc) || palette(0)) return 2478;
    uintptr_t (*new_pal)(const void *) = GetProcAddress(gdi, "CreatePalette");
    uintptr_t (*select_pal)(uintptr_t,uintptr_t,int) = GetProcAddress(gdi, "SelectPalette");
    unsigned (*realize)(uintptr_t) = GetProcAddress(gdi, "RealizePalette");
    unsigned (*entries)(uintptr_t,unsigned,unsigned,unsigned *) = GetProcAddress(gdi, "GetPaletteEntries");
    if (!new_pal || !select_pal || !realize || !entries) return 2479;
    struct { uint16_t version, count; unsigned colors[2]; } pal = {0x300,2,{0x102030,0x405060}};
    uintptr_t handle = new_pal(&pal);
    pal.colors[1] = 0;
    uintptr_t previous = select_pal(dc,handle,0);
    if (!handle || !previous || realize(dc) || entries(handle,1,2,pal.colors) != 1 ||
        pal.colors[0] != 0x405060 || pal.colors[1] || !save(dc) ||
        select_pal(dc,previous,1) != handle || del(handle) || !restore(dc,-1) ||
        select_pal(dc,previous,0) != handle || !del(handle)) return 2480;
    int old = mode(dc);
    if (!old || change(dc,4) != old || mode(dc) != 4 ||
        change(dc,old) != 4 || mode(dc) != old) return 2475;
    return 0;
}
