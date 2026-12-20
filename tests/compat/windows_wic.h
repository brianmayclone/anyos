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
    static const unsigned ctx_id[] = {0xe8f7fe7a,0x466d191c,0x569795ad,0x98a9bd78};
    D2Object *ctx, *image;
    if (D2_QUERY(t,ctx_id,&ctx) || ctx != t) return 0;
    D2_FN(ctx,75,void,D2Object **)(ctx,&image);
    if (!image || D2_DROP(image) != 1 || D2_DROP(ctx) != 1) return 0;
    unsigned pixels[6];
    unsigned (*read)(D2Object *,const int *,unsigned,unsigned,void *) =
        D2_FN(bitmap,7,unsigned,const int *,unsigned,unsigned,void *);
    float color[] = {1.f,0.f,0.f,.5f};
    D2_BEGIN(t);
    D2_FN(t,47,void,const float *)(t,color);
    if (read(bitmap,NULL,12,24,pixels) != 0x88982f0d || D2_END(t,NULL,NULL) ||
        read(bitmap,NULL,12,24,pixels) || pixels[0] != 0x80800000 || pixels[5] != pixels[0])
        return 0;
    unsigned source[5] = {0xff112233,0xff445566,0,0xff123456,0xffabcdef};
    struct { unsigned format, alpha; float x,y; } desc = {87,1,96,96};
    D2Size size = {2,2};
    unsigned (*create)(D2Object *,D2Size,const void *,unsigned,const void *,D2Object **) =
        D2_FN(t,4,unsigned,D2Size,const void *,unsigned,const void *,D2Object **);
    if (!create(t,size,source,4,&desc,&image) || image ||
        create(t,size,source,12,&desc,&image) || !image) return 0;
    source[0] = 0;
    D2_BEGIN(t);
    D2_FN(t,26,void,D2Object *,void *,float,unsigned,void *)(t,image,NULL,1.f,0,NULL);
    if (D2_END(t,NULL,NULL) || D2_DROP(image) || read(bitmap,NULL,12,24,pixels) ||
        pixels[0] != 0xff112233 || pixels[1] != source[1] || pixels[2] != 0x80800000 ||
        pixels[3] != source[3] || pixels[4] != source[4]) return 0;
    // Import both classic and device-context snapshots. Clearing the WIC
    // target afterwards must leave each independently owned image intact.
    D2Object *old, *modern, *memory;
    struct { unsigned format, alpha; float x,y; unsigned options; void *color; }
        props1 = {87,1,96,96,0,NULL};
    if (D2_FN(t,5,unsigned,D2Object *,void *,D2Object **)(t,bitmap,NULL,&old) ||
        D2_FN(t,58,unsigned,D2Object *,void *,D2Object **)(t,bitmap,&props1,&modern)) return 0;
    props1.options = 1;
    if (D2_FN(t,57,unsigned,D2Size,const void *,unsigned,void *,D2Object **)(
            t,size,source,12,&props1,&memory) || D2_FN(memory,12,unsigned)(memory) != 1)
        return 0;
    props1.options = 4;
    if (!D2_FN(t,58,unsigned,D2Object *,void *,D2Object **)(t,bitmap,&props1,&image) || image)
        return 0;
    D2_BEGIN(t);
    D2_FN(t,47,void,const float *)(t,NULL);
    const float top[] = {0,0,3,1}, bottom[] = {0,1,3,2}, offset[] = {0,1};
    D2_FN(t,83,void,D2Object *,void *,const float *,unsigned,unsigned)(t,old,NULL,top,0,0);
    D2_FN(t,83,void,D2Object *,const float *,const float *,unsigned,unsigned)(
        t,modern,offset,bottom,0,0);
    if (D2_END(t,NULL,NULL) || read(bitmap,NULL,12,24,pixels) || pixels[0] != 0xff112233 ||
        pixels[1] != source[1] || pixels[2] != 0x80800000 || pixels[3] != source[3] ||
        pixels[4] != source[4] || pixels[5] != 0x80800000 ||
        D2_DROP(memory) || D2_DROP(old) || D2_DROP(modern)) return 0;
    if (D2_FN(bitmap,8,unsigned,const int *,unsigned,D2Object **)(bitmap,NULL,1,&lock)) return 0;
    D2_BEGIN(t);
    if (D2_END(t,NULL,NULL) != 0x88982f0d || D2_DROP(lock)) return 0;
    D2_BEGIN(t);
    if (D2_DROP(t) || read(bitmap,NULL,12,24,pixels) || D2_DROP(bitmap)) return 0;
    return 1;
}
