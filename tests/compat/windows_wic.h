// SPDX-License-Identifier: MIT
// Win64 WIC via the public proxy and IWICBitmapSource / IWICBitmapLock slots.
static int test_wic(void) {
    static const unsigned bgra[] = {0x6fddc324,0x4bfe4e03,0x773d85b1,0x0fc98d76};
    static const unsigned pbgra[] = {0x6fddc324,0x4bfe4e03,0x773d85b1,0x10c98d76};
    static const unsigned source[] = {0x120,0x4877a8f2,0x2bfd0aba,0x94fb4566};
    static const unsigned pixels[] = {0x80ff4000,0x00010203,0xcccccccc,0xff123456,0xffffffff};
    uintptr_t dll = LoadLibraryA("WindowsCodecs.dll");
    unsigned (*make)(unsigned,D2Object **) = GetProcAddress(dll,"WICCreateImagingFactory_Proxy");
    unsigned (*convert)(const void *,D2Object *,D2Object **) = GetProcAddress(dll,"WICConvertBitmapSource");
    D2Object *f, *b, *q, *copy, *lock;
    if (!dll || !make || !convert || make(0x236,&f) || !f) return 0;
    unsigned (*memory)(D2Object *,unsigned,unsigned,const void *,unsigned,unsigned,const void *,D2Object **) =
        D2_FN(f,20,unsigned,unsigned,unsigned,const void *,unsigned,unsigned,const void *,D2Object **);
    if (!memory(f,2,2,bgra,12,19,pixels,&b) || b || memory(f,2,2,bgra,12,20,pixels,&b) ||
        D2_QUERY(b,source,&q) || q != b || D2_DROP(q) != 1 || convert(pbgra,b,&copy)) return 0;
    unsigned out[4];
    unsigned (*read)(D2Object *,const int *,unsigned,unsigned,void *) =
        D2_FN(b,7,unsigned,const int *,unsigned,unsigned,void *);
    if (read(copy,NULL,8,15,out) != 0x88982f8c || read(copy,NULL,8,16,out) ||
        out[0] != 0x80802000 || out[1] || out[2] != pixels[3] || out[3] != pixels[4]) return 0;
    int rect[] = {1,0,1,2};
    unsigned bytes, stride, *data;
    if (D2_FN(b,8,unsigned,const int *,unsigned,D2Object **)(b,rect,2,&lock) ||
        D2_FN(lock,4,unsigned,unsigned *)(lock,&stride) || stride != 8 ||
        D2_FN(lock,5,unsigned,unsigned *,unsigned **)(lock,&bytes,&data) ||
        bytes != 12 || data[0] != pixels[1] || data[2] != pixels[4] ||
        read(b,NULL,8,16,out) != 0x88982f0d) return 0;
    *data = 0xffabcdef;
    if (D2_DROP(lock) || read(b,rect,4,8,out) || out[0] != 0xffabcdef || out[1] != pixels[4])
        return 0;
    rect[0] = -1;
    return read(b,rect,4,8,out) == 0x80070057 && !D2_DROP(copy) && !D2_DROP(b) && !D2_DROP(f);
}

// A WIC target holds a bitmap reference, but only owns its write lock
// between BeginDraw and EndDraw. Check the actual premultiplied bytes.
static int test_wic_target(D2Object *factory) {
    static const unsigned pbgra[] = {0x6fddc324,0x4bfe4e03,0x773d85b1,0x10c98d76};
    uintptr_t dll = LoadLibraryA("WindowsCodecs.dll");
    unsigned (*make)(unsigned,D2Object **) = GetProcAddress(dll,"WICCreateImagingFactory_Proxy");
    D2Object *wic, *bitmap, *t = (void *)1, *lock;
    if (!make || make(0x236, &wic) ||
        D2_FN(wic,17,unsigned,unsigned,unsigned,const void *,unsigned,D2Object **)(
            wic, 3, 2, pbgra, 2, &bitmap) || D2_DROP(wic)) return 0;
    D2Props props = {1,87,1,96,96,0,0};
    unsigned (*target)(D2Object *,D2Object *,D2Props *,D2Object **) =
        D2_FN(factory,13,unsigned,D2Object *,D2Props *,D2Object **);
    if (!target(factory,NULL,&props,&t) || t || target(factory,bitmap,&props,&t) || !t)
        return 0;
    unsigned pixels[6];
    unsigned (*read)(D2Object *,const int *,unsigned,unsigned,void *) =
        D2_FN(bitmap,7,unsigned,const int *,unsigned,unsigned,void *);
    float color[] = {1.f,0.f,0.f,.5f};
    D2_BEGIN(t);
    D2_FN(t,47,void,const float *)(t,color);
    if (read(bitmap,NULL,12,24,pixels) != 0x88982f0d || D2_END(t,NULL,NULL) ||
        read(bitmap,NULL,12,24,pixels) || pixels[0] != 0x80800000 || pixels[5] != pixels[0])
        return 0;
    if (D2_FN(bitmap,8,unsigned,const int *,unsigned,D2Object **)(bitmap,NULL,1,&lock)) return 0;
    D2_BEGIN(t);
    if (D2_END(t,NULL,NULL) != 0x88982f0d || D2_DROP(lock)) return 0;
    D2_BEGIN(t);
    if (D2_DROP(t) || read(bitmap,NULL,12,24,pixels) || D2_DROP(bitmap)) return 0;
    return 1;
}
