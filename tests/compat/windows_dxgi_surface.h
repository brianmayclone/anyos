// SPDX-License-Identifier: MIT
// Only allocation is WXE-specific. Render and read back through the
// public ID2D1Factory, ID2D1RenderTarget and IDXGISurface interfaces.
static int test_dxgi_surface(D2Object *factory) {
    typedef struct { unsigned w, h, format, samples, quality; } Desc;
    typedef struct { int pitch; unsigned *bits; } Map;
    static const unsigned surface_id[] = {0xcafcb56c,0x48896ac3,0x239e47bf,0xec60d2bb};
    static const unsigned hwnd_id[] = {0x2cd90698,0x11dc12e2,0x1100ed9f,0xf955a043};
    uintptr_t dll = LoadLibraryA("wxegdi.dll");
    unsigned (*allocate)(Desc *, D2Object **) = GetProcAddress(dll, "WxeCreateSoftwareSurface");
    Desc desc = {13, 9, 87, 2, 0}, actual;
    D2Object *s = (void *)1, *target = (void *)1, *brush, *copy;
    if (!dll || !allocate || allocate(&desc, &s) != 0x887a0004 || s) return 130;
    desc.samples = 1;
    if (allocate(&desc, &s) || !s || D2_QUERY(s, surface_id, &copy) || copy != s ||
        D2_DROP(copy) != 1 || D2_FN(s, 8, unsigned, Desc *)(s, &actual) ||
        actual.w != 13 || actual.h != 9 || actual.format != 87 || actual.samples != 1)
        return 131;
    D2Props props = {1,28,1,96,96,0,0};
    unsigned (*bind)(D2Object *, D2Object *, D2Props *, D2Object **) =
        D2_FN(factory, 15, unsigned, D2Object *, D2Props *, D2Object **);
    if (bind(factory, s, &props, &target) != 0x88982f80 || target) return 132;
    props.format = 0;
    if (bind(factory, s, &props, &target) || !target ||
        D2_QUERY(target, hwnd_id, &copy) != 0x80004002 || copy)
        return 133;
    unsigned (*map)(D2Object *, Map *, unsigned) = D2_FN(s, 9, unsigned, Map *, unsigned);
    unsigned (*unmap)(D2Object *) = D2_FN(s, 10, unsigned);
    Map view;
    if (map(s, &view, 0) != 0x887a0001 || map(s, &view, 2) ||
        view.pitch <= 13 * 4 || view.pitch % 4 || !view.bits)
        return 134;
    unsigned stride = view.pitch / 4;
    view.bits[stride - 1] = 0x12345678;
    D2_BEGIN(target);
    if (D2_END(target, NULL, NULL) != 0x887a0001 || unmap(s) || unmap(s) != 0x887a0001)
        return 135;
    float blue[] = {0,0,1,1}, red[] = {1,0,0,.5f}, rect[] = {2,2,10,8};
    if (D2_FN(target, 8, unsigned, float *, void *, D2Object **)(target, red, NULL, &brush))
        return 136;
    D2_BEGIN(target);
    if (map(s, &view, 1) != 0x887a0001) return 137;
    D2_FN(target, 47, void, float *)(target, blue);
    D2_FN(target, 17, void, float *, D2Object *)(target, rect, brush);
    if (D2_END(target, NULL, NULL) || map(s, &view, 1) ||
        view.bits[0] != 0xff0000ff || view.bits[stride - 1] != 0x12345678 ||
        view.bits[4 * stride + 4] != 0xff80007f || view.bits[8 * stride + 12] != 0xff0000ff ||
        unmap(s) || D2_DROP(brush))
        return 138;
    D2_BEGIN(target);
    if (D2_DROP(target) || map(s, &view, 1) || unmap(s) || D2_DROP(s)) return 139;
    // Both operations exceed the GPU threshold. Verify every pixel as
    // well as the padding, on a compute-capable and a CPU-only display.
    desc.w = 259;
    desc.h = 145;
    if (allocate(&desc, &s) || bind(factory, s, &props, &target)) return 140;
    red[3] = 1;
    if (D2_FN(target, 8, unsigned, float *, void *, D2Object **)(target, red, NULL, &brush))
        return 141;
    float large[] = {2,3,259,144}, clip[] = {7,8,251,141};
    D2_BEGIN(target);
    D2_FN(target, 47, void, float *)(target, blue);
    D2_FN(target, 45, void, float *, unsigned)(target, clip, 1);
    D2_FN(target, 17, void, float *, D2Object *)(target, large, brush);
    D2_FN(target, 46, void)(target);
    if (D2_END(target, NULL, NULL) || map(s, &view, 1)) return 142;
    stride = view.pitch / 4;
    for (unsigned y = 0; y < desc.h; ++y)
        for (unsigned x = 0; x < stride; ++x) {
            unsigned expected = x >= desc.w ? 0 :
                (x >= 7 && x < 251 && y >= 8 && y < 141) ? 0xffff0000 : 0xff0000ff;
            if (view.bits[y * stride + x] != expected) return 143;
        }
    if (unmap(s) || D2_DROP(brush) || D2_DROP(target) || D2_DROP(s)) return 144;
    return 0;
}
