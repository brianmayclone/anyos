// SPDX-License-Identifier: MIT
// D3D10.1 has device commands and texture Map, unlike D3D11's context.
#pragma once
typedef unsigned (*D310Create)(void *, unsigned, uintptr_t, unsigned, unsigned, unsigned, void **);
static int test_d3d10_format(D310Create create, unsigned format) {
    static const unsigned device_id[4] = {0x9b7e4c8f,0x4106342c,0x274f9fa1,0xf089f604};
    static const unsigned tex_id[4] = {0x9b7e4c04,0x4106342c,0x274f9fa1,0xf089f604};
    static const unsigned thread_id[4] = {0x9b7e4e00,0x4106342c,0x274f9fa1,0xf089f604};
    static const float red[] = {1, 0, 0, 1};
    unsigned desc[11], readback[11];
    for (unsigned i = 0; i < 11; i++) desc[i] = 0;
    desc[0] = 259; desc[1] = 145;
    desc[2] = desc[3] = desc[5] = 1;
    desc[4] = format; desc[8] = 0x20;
    void *result = NULL;
    if (create(NULL, 5, 0, 0x30, 0x9100, 32, &result) || !result) return 0;
    D2Object *dev = result, *copy, *tex, *staging, *target;
    if (D2_QUERY(dev, device_id, &copy) || copy != dev || D2_DROP(copy) != 1 ||
        D2_FN(dev, 100, unsigned)(dev) != 0x9100 || D2_FN(dev, 94, unsigned)(dev) != 0x30)
        return 0;
    D2Object *mt;
    if (D2_QUERY(dev, thread_id, &mt) || D2_QUERY(mt, device_id, &copy) ||
        copy != dev || D2_DROP(copy) != 2 || !D2_FN(mt, 6, unsigned)(mt) ||
        !D2_FN(mt, 5, unsigned, int)(mt, 0) || D2_FN(mt, 6, unsigned)(mt) ||
        D2_FN(mt, 5, unsigned, int)(mt, 1) || !D2_FN(mt, 6, unsigned)(mt))
        return 0;
    unsigned (*make)(D2Object *, const unsigned *, void *, D2Object **) =
        D2_FN(dev, 73, unsigned, const unsigned *, void *, D2Object **);
    if (make(dev, desc, NULL, &tex) || D2_QUERY(tex, tex_id, &copy) ||
        copy != tex || D2_DROP(copy) != 1 ||
        D2_FN(dev, 76, unsigned, D2Object *, void *, D2Object **)(dev, tex, NULL, &target))
        return 0;
    D2_FN(tex, 12, void, unsigned *)(tex, readback);
    for (unsigned i = 0; i < 11; i++) if (readback[i] != desc[i]) return 0;
    D2_FN(mt, 3, void)(mt);
    D2_FN(mt, 3, void)(mt);
    D2_FN(dev, 35, void, D2Object *, const float *)(dev, target, red);
    desc[7] = 3; desc[8] = 0; desc[9] = 0x20000;
    if (make(dev, desc, NULL, &staging)) return 0;
    static const unsigned box[] = {258, 144, 0, 259, 145, 1};
    unsigned pixel = 0xff357911;
    D2_FN(dev, 34, void, D2Object *, unsigned, const unsigned *, void *, unsigned, unsigned)
        (dev, tex, 0, box, &pixel, 4, 0);
    D2_FN(dev, 33, void, D2Object *, D2Object *)(dev, staging, tex);
    D2_FN(dev, 32, void, D2Object *, unsigned, unsigned, unsigned, unsigned,
          D2Object *, unsigned, const unsigned *)(dev, staging, 0, 1, 0, 0, tex, 0, box);
    D2_FN(mt, 4, void)(mt);
    D2_FN(mt, 4, void)(mt);
    D2_DROP(mt);
    D2_DROP(target);
    D2_DROP(tex);
    if (D2_DROP(dev) != 1) return 0;
    struct { unsigned char *data; unsigned pitch; } mapped;
    unsigned (*map)(D2Object *, unsigned, unsigned, unsigned, void *) =
        D2_FN(staging, 10, unsigned, unsigned, unsigned, unsigned, void *);
    if (map(staging, 0, 1, 0, &mapped) || !mapped.data || mapped.pitch < desc[0] * 4 ||
        *(unsigned *)mapped.data != (format == 28 ? 0xff0000ff : 0xffff0000) || ((unsigned *)mapped.data)[1] != pixel ||
        *(unsigned *)(mapped.data + 144 * mapped.pitch + 258 * 4) != pixel)
        return 0;
    D2_FN(staging, 11, void, unsigned)(staging, 0);
    return D2_DROP(staging) == 0;
}

static int test_d3d10(D310Create create) {
    return test_d3d10_format(create, 87) && test_d3d10_format(create, 28);
}
