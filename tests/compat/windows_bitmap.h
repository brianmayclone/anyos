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
    int old = mode(dc);
    if (!old || change(dc,4) != old || mode(dc) != 4 ||
        change(dc,old) != 4 || mode(dc) != old) return 2475;
    return 0;
}
