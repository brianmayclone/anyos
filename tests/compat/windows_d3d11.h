// SPDX-License-Identifier: MIT
// Use only the Win64 SDK ABI for the device, texture and readback.
IMPORT uintptr_t GetStdHandle(unsigned);
IMPORT int WriteFile(uintptr_t, const void *, unsigned, unsigned *, void *);
typedef unsigned (*D3Create)(void *, unsigned, uintptr_t, unsigned, const unsigned *,
                             unsigned, unsigned, void **, unsigned *, void **);
static __declspec(noinline) int test_dxgi_device3(D2Object *d, D2Object *dx) {
    static const unsigned ids[][4] = {
        {0x77db970f,0x48ba6276,0x010728ba,0x2c39b443},
        {0x05008617,0x4051fbfd,0x481490a7,0xa9f6b484},
        {0x6007896c,0x4afd3244,0xd3a618bf,0x2350dabe},
    };
    for (unsigned i = 0; i < 3; i++) {
        D2Object *tmp;
        if (D2_QUERY(d,ids[i],&tmp) || tmp != dx) return 0;
        D2_DROP(tmp);
    }
    unsigned limit;
    if (D2_FN(dx,13,unsigned,unsigned *)(dx,&limit) || limit != 3 ||
        D2_FN(dx,12,unsigned,unsigned)(dx,16) ||
        D2_FN(dx,12,unsigned,unsigned)(dx,17) != 0x887a0001 ||
        D2_FN(dx,13,unsigned,unsigned *)(dx,&limit) || limit != 16 ||
        D2_FN(dx,12,unsigned,unsigned)(dx,0) ||
        D2_FN(dx,13,unsigned,unsigned *)(dx,&limit) || limit != 3 ||
        !D2_FN(dx,14,unsigned,unsigned,void *,unsigned)(dx,0,NULL,1) ||
        !D2_FN(dx,15,unsigned,unsigned,void *,void *)(dx,0,NULL,NULL)) return 0;
    uintptr_t event = CreateEventExW(NULL,NULL,0,0x100002);
    if (!event || WaitForSingleObject(event,0) != 258 ||
        D2_FN(dx,16,unsigned,uintptr_t)(dx,event) || WaitForSingleObject(event,0) ||
        !CloseHandle(event)) return 0;
    D2_FN(dx,17,void)(dx);
    return 1;
}

// Exercise DXGI through the public Win64 vtables. No WXE types or headers.
static int test_d3d_adapter(D3Create create, unsigned driver, D2Object *d, D2Object *tex) {
    static const unsigned unknown[] = {0,0,0xc0,0x46000000};
    static const unsigned device[] = {0xdb6f6ddb,0x4e88ac77,0x9d815382,0x40f1bbf9};
    static const unsigned dxgi[] = {0x54ec77fa,0x44e61377,0xfd88328c,0x4cc8445f};
    static const unsigned surface[] = {0xcafcb56c,0x48896ac3,0x239e47bf,0xec60d2bb};
    static const unsigned adapter[] = {0x2411e7e1,0x4ccf12ac,0x989714bd,0xc04d53e8};
    static const unsigned adapter1[] = {0x29038f61,0x46263839,0x6808fd91,0x051a0179};
    static const unsigned factory[] = {0x7b7166ec,0x44ae21c7,0xaec91ab2,0x69e31a32};
    static const unsigned factory1[] = {0x770aae78,0x4dbaf26f,0x3c2529a8,0x87b3d183};
    struct Desc {
        uint16_t name[128];
        unsigned vendor, device, subsystem, revision;
        uint64_t video, system, shared, luid;
        unsigned flags, pad;
    } one, base;
    _Static_assert(sizeof(struct Desc) == 312, "DXGI_ADAPTER_DESC1");
    D2Object *dx, *a, *f, *s, *tmp, *second, *identity;
    if (D2_QUERY(d, dxgi, &dx) || !dx || D2_QUERY(dx, unknown, &tmp) || tmp != d) return 0;
    D2_DROP(tmp);
    if (!test_dxgi_device3(d,dx) || D2_QUERY(dx, device, &tmp) || tmp != d) return 0;
    D2_DROP(tmp);
    if (D2_QUERY(tex, surface, &s) || !s ||
        D2_FN(s,7,unsigned,const void *,D2Object **)(s,dxgi,&tmp) || tmp != dx) return 0;
    D2_DROP(tmp);
    D2_DROP(s);
    if (D2_FN(dx,7,unsigned,D2Object **)(dx,&a) || !a ||
        D2_FN(dx,6,unsigned,const void *,D2Object **)(dx,adapter,&tmp) || tmp != a) return 0;
    D2_DROP(tmp);
    D2_DROP(dx);
    if (D2_QUERY(a, adapter1, &tmp) || tmp != a) return 0;
    D2_DROP(tmp);
    if (D2_QUERY(a, unknown, &tmp) || tmp != a) return 0;
    D2_DROP(tmp);
    base.flags = 0x12345678;
    if (D2_FN(a,8,unsigned,void *)(a,&base) || base.flags != 0x12345678 ||
        D2_FN(a,10,unsigned,void *)(a,&one) || one.flags != (driver == 5 ? 2u : 0u) ||
        !one.luid || !one.name[0] || one.name[127] || one.vendor || one.device ||
        one.subsystem || one.revision || one.video || one.system || one.shared) return 0;
    for (unsigned i = 0; i < 304; ++i)
        if (((unsigned char *)&one)[i] != ((unsigned char *)&base)[i]) return 0;
    uint64_t version = 1;
    if (D2_FN(a,9,unsigned,const void *,uint64_t *)(a,device,&version) != 0x887a0004 ||
        version || D2_FN(a,7,unsigned,unsigned,D2Object **)(a,1,&tmp) != 0x887a0002 || tmp)
        return 0;
    // Only one adapter has the monitor, see windows_dxgi_output.c.
    unsigned monitor = D2_FN(a,7,unsigned,unsigned,D2Object **)(a,0,&tmp);
    if (monitor ? monitor != 0x887a0002 || tmp : !tmp || D2_DROP(tmp)) return 0;
    if (D2_FN(a,6,unsigned,const void *,D2Object **)(a,factory1,&f) || !f ||
        D2_FN(a,6,unsigned,const void *,D2Object **)(a,factory,&tmp) || tmp != f) return 0;
    D2_DROP(tmp);
    D2_DROP(a);
    if (D2_FN(f,12,unsigned,unsigned,D2Object **)(f,0,&a) || !a ||
        D2_FN(f,7,unsigned,unsigned,D2Object **)(f,0,&tmp) || tmp != a) return 0;
    D2_DROP(tmp);
    D2_DROP(f);
    // Retain only the DXGI interface to a second device. Its adapter and
    // canonical IUnknown must survive release of the original D3D reference.
    // That identity need not be the ID3D11Device pointer itself.
    if (create(a,0,0,0,NULL,0,7,(void **)&second,NULL,NULL) ||
        D2_QUERY(second,unknown,&identity) || D2_QUERY(second,dxgi,&dx)) return 0;
    D2_DROP(second);
    D2_DROP(identity);
    if (D2_QUERY(dx,unknown,&tmp) || tmp != identity) return 0;
    D2_DROP(tmp);
    if (D2_FN(dx,7,unsigned,D2Object **)(dx,&tmp) || tmp != a) return 0;
    D2_DROP(tmp);
    if (D2_DROP(dx)) return 0;
    D2_DROP(a);
    return 1;
}

static int test_blend_state(D2Object *d, D2Object *ctx) {
    static const unsigned blend[] = {0x75b68faa,0x4159347d,0x64a0458f,0x9acd010f};
    unsigned desc[66], copied[66], mask;
    for (unsigned i = 0; i < 66; ++i) desc[i] = 0;
    desc[2] = desc[5] = desc[8] = 1;
    desc[3] = desc[6] = 2;
    desc[4] = desc[7] = 6;
    desc[9] = 15;
    D2Object *s = NULL, *copy = NULL;
    unsigned (*make)(D2Object *, const unsigned *, D2Object **) =
        D2_FN(d, 20, unsigned, const unsigned *, D2Object **);
    if (make(d, desc, NULL) != 1 || make(d, desc, &s) || !s ||
        make(d, desc, &copy) || copy != s || D2_DROP(copy) != 1 ||
        D2_QUERY(s, blend, &copy) || copy != s || D2_DROP(copy) != 1)
        return 0;
    D2_FN(s, 3, void, D2Object **)(s, &copy);
    if (copy != d) return 0;
    D2_DROP(copy);
    D2_FN(s, 7, void, unsigned *)(s, copied);
    for (unsigned i = 0; i < 10; ++i)
        if (desc[i] != copied[i]) return 0;
    desc[5] = 99;
    if (make(d, desc, &copy) != 0x80070057 || copy) return 0;
    float factors[4] = {0.25f, 0.5f, 0.75f, 1};
    D2_FN(ctx, 35, void, D2Object *, const float *, unsigned)(ctx, s, factors, 0x5500);
    if (D2_DROP(s) != 1) return 0;
    factors[1] = 0;
    D2_FN(ctx, 91, void, D2Object **, float *, unsigned *)(ctx, &copy, factors, &mask);
    if (copy != s || factors[1] != 0.5f || mask != 0x5500 || D2_DROP(copy) != 1)
        return 0;
    D2_FN(ctx, 110, void)(ctx);
    D2_FN(ctx, 91, void, D2Object **, float *, unsigned *)(ctx, &copy, factors, &mask);
    return !copy && factors[0] == 1 && factors[2] == 1 && mask == 0xffffffffu;
}

static int test_texture_views(D2Object *d) {
    static const unsigned srv_id[] = {0xb0e06fe0,0x4e1a8192,0xd736cab1,0xb2104741};
    static const unsigned desc[11] = {3,3,1,1,87,1,0,0,0x28,0,0};
    unsigned view[6];
    view[0] = 87; view[1] = 4; view[2] = 0; view[3] = 0xffffffff;
    view[4] = view[5] = 0;
    D2Object *tex = NULL, *rtv = NULL, *srv = NULL, *copy = NULL;
    unsigned (*make)(D2Object *, D2Object *, const unsigned *, D2Object **) =
        D2_FN(d, 7, unsigned, D2Object *, const unsigned *, D2Object **);
    if (D2_FN(d,5,unsigned,const unsigned *,void *,D2Object **)(d,desc,NULL,&tex) ||
        D2_FN(d,9,unsigned,D2Object *,void *,D2Object **)(d,tex,NULL,&rtv) ||
        make(d, tex, view, NULL) != 1 || make(d, tex, view, &srv) || !srv ||
        D2_QUERY(srv, srv_id, &copy) || copy != srv || D2_DROP(copy) != 1 ||
        D2_QUERY(rtv, srv_id, &copy) != 0x80004002 || copy)
        return 0;
    view[2] = 1;
    if (make(d, tex, view, &copy) != 0x80070057 || copy) return 0;
    D2_DROP(rtv);
    D2_DROP(tex);
    D2_FN(srv, 7, void, D2Object **)(srv, &copy);
    if (copy != tex) return 0;
    D2_FN(srv, 8, void, unsigned *)(srv, view);
    return view[0] == 87 && view[1] == 4 && !view[2] && view[3] == 1 &&
           !D2_DROP(srv) && !D2_DROP(copy);
}

// A hardware-only D2D renderer needs a real compute adapter even when
// the underlying texture belongs to WARP. Verify the resulting pixels
// through the D3D owner, and require failure if no GPU is available.
static int test_d2d_hardware(D2Object *device, D2Object *context, int gpu) {
    static const unsigned factory[] = {0x06152247,0x465a6f50,0x8b114592,0x07603bfd};
    static const unsigned surface[] = {0xcafcb56c,0x48896ac3,0x239e47bf,0xec60d2bb};
    unsigned desc[11];
    for (unsigned i = 0; i < 11; ++i) desc[i] = 0;
    desc[0] = desc[1] = 10; desc[2] = desc[3] = desc[5] = 1;
    desc[4] = 87; desc[8] = 0x28;
    D2Object *f, *tex, *s, *target = (void *)1;
    unsigned (*make)(unsigned, const void *, const unsigned *, D2Object **) =
        GetProcAddress(LoadLibraryA("d2d1.dll"), "D2D1CreateFactory");
    if (!make || make(0, factory, NULL, &f) ||
        D2_FN(device,5,unsigned,unsigned *,void *,D2Object **)(device,desc,NULL,&tex) ||
        D2_QUERY(tex,surface,&s)) return 0;
    D2Props props = {2,0,1,0,0,0,0};
    unsigned hr = D2_FN(f,15,unsigned,D2Object *,D2Props *,D2Object **)(f,s,&props,&target);
    if (gpu) {
        if (hr || !target || !D2_FN(target,56,int,D2Props *)(target,&props)) return 0;
        static const unsigned ctx_id[] = {0xe8f7fe7a,0x466d191c,0x569795ad,0x98a9bd78};
        D2Object *ctx, *image, *owner, *original;
        if (D2_QUERY(target,ctx_id,&ctx) || ctx != target) return 0;
        D2_FN(ctx,73,void,D2Object **)(ctx,&owner);
        D2_FN(ctx,75,void,D2Object **)(ctx,&image);
        if (!owner || !image || D2_DROP(ctx) != 1) return 0;
        static const unsigned dw_id[] = {0xb859ee5a,0x4b5bd838,0xdc1ae8a2,0x48db937d};
        unsigned (*write_factory)(unsigned, const void *, D2Object **) =
            GetProcAddress(LoadLibraryA("dwrite.dll"), "DWriteCreateFactory");
        D2Object *state, *write, *params, *held;
        if (!write_factory || write_factory(1,dw_id,&write) ||
            D2_FN(write,10,unsigned,D2Object **)(write,&params)) return 0;
        D2_DROP(write);
        struct { unsigned aa, text; uint64_t tags[2]; float matrix[6]; } state_desc;
        if (D2_FN(f,12,unsigned,void *,void *,D2Object **)(f,NULL,params,&state) || !state) return 0;
        if (D2_DROP(params) != 1) return 0;
        D2_FN(state,4,void,void *)(state,&state_desc);
        if (state_desc.matrix[0] != 1 || state_desc.matrix[3] != 1 || state_desc.tags[0]) return 0;
        state_desc.aa = 1; state_desc.text = 2; state_desc.tags[1] = 0x101010101ull; state_desc.matrix[5] = 4;
        D2_FN(state,5,void,void *)(state,&state_desc);
        D2_FN(target,44,void,D2Object *)(target,state);
        uint64_t a, b;
        D2_FN(target,39,void,uint64_t *,uint64_t *)(target,&a,&b);
        D2_FN(target,31,void,float *)(target,state_desc.matrix);
        if (a || b != state_desc.tags[1] || state_desc.matrix[5] != 4 ||
            !D2_FN(target,33,unsigned)(target) || D2_FN(target,35,unsigned)(target) != 2) return 0;
        D2_FN(target,38,void,uint64_t,uint64_t)(target,111,222);
        D2_FN(target,43,void,D2Object *)(target,state);
        D2_FN(state,4,void,void *)(state,&state_desc);
        if (state_desc.tags[0] != 111 || state_desc.tags[1] != 222 || D2_DROP(state)) return 0;
        D2_FN(target,37,void,D2Object **)(target,&held);
        if (held != params || D2_DROP(held) != 1) return 0;
        const float blue[] = {0,0,1,1};
        D2_BEGIN(target);
        D2_FN(target,47,void,const float *)(target,blue);
        if (D2_END(target,NULL,NULL) || D2_DROP(target)) return 0;
        if (D2_FN(image,13,unsigned,D2Object **)(image,&original) || original != s) return 0;
        D2_DROP(original);
        if (D2_DROP(image) || D2_DROP(owner)) return 0;
        D2Object *read;
        desc[7] = 3; desc[8] = 0; desc[9] = 0x20000;
        if (D2_FN(device,5,unsigned,unsigned *,void *,D2Object **)(device,desc,NULL,&read)) return 0;
        D2_FN(context,47,void,D2Object *,D2Object *)(context,read,tex);
        struct { void *data; unsigned pitch, depth; } view;
        if (D2_FN(context,14,unsigned,D2Object *,unsigned,unsigned,unsigned,void *)(context,read,0,1,0,&view) ||
            !view.data || view.pitch < 40) return 0;
        for (unsigned y = 0; y < 10; ++y) {
            const unsigned *row = (const unsigned *)((char *)view.data + view.pitch*y);
            for (unsigned x = 0; x < 10; ++x)
                if (row[x] != 0xff0000ff) return 0;
        }
        D2_FN(context,15,void,D2Object *,unsigned)(context,read,0);
        D2_DROP(read);
    } else if (hr != 0x8899000b || target) return 0;
    D2_DROP(s); D2_DROP(tex); D2_DROP(f);
    return 1;
}

static int test_d3d_format(D3Create create, unsigned driver, unsigned format) {
    // The first level that exists decides. This one selects the built-in device.
    static const unsigned levels[] = {0x9100, 0xa000, 0xb000};
    static const unsigned device_id[] = {0xdb6f6ddb,0x4e88ac77,0x9d815382,0x40f1bbf9};
    struct Mapped { void *data; unsigned pitch, depth; } view;
    unsigned desc[11];
    for (unsigned i=0;i<11;++i) desc[i]=0;
    desc[0]=driver == 1 ? 2048 : 259; desc[1]=driver == 1 ? 2048 : 145; desc[2]=desc[3]=desc[5]=1; desc[4]=format; desc[8]=0x20;
    D2Object *d = NULL, *c = NULL, *tex = NULL, *read = NULL, *rtv = NULL, *tmp = NULL;
    unsigned level = 0, support = 0, written;
    unsigned hr = create(NULL,driver,0,0x20,levels,3,7,(void **)&d,&level,(void **)&c);
    if (driver == 1 && hr == 0x887a0004) return !d && !c && !level;
    if (hr || !d || !c || level != 0x9100 || D2_QUERY(d, device_id, &tmp) || tmp != d)
        return 0;
    D2_DROP(tmp);
    D2_FN(d,40,void,D2Object **)(d,&tmp);
    if (tmp != c) return 0;
    D2_DROP(tmp);
    unsigned topology = ~0u;
    D2_FN(c,83,void,unsigned *)(c,&topology);
    if (topology) return 0;
    D2_FN(c,24,void,unsigned)(c,4);
    D2_FN(c,24,void,unsigned)(c,~0u);
    D2_FN(c,83,void,unsigned *)(c,&topology);
    if (topology != 4) return 0;
    D2_FN(c,110,void)(c);
    D2_FN(c,83,void,unsigned *)(c,&topology);
    if (topology) return 0;
    if (D2_FN(d,29,unsigned,unsigned,unsigned *)(d,format,&support) || !(support & 0x4000))
        return 0;
    unsigned (*make)(D2Object *,const unsigned *,void *,D2Object **) =
        D2_FN(d,5,unsigned,const unsigned *,void *,D2Object **);
    if (make(d,desc,NULL,&tex) || !tex ||
        D2_FN(d,9,unsigned,D2Object *,void *,D2Object **)(d,tex,NULL,&rtv) || !rtv)
        return 0;
    unsigned gpu_level = 0;
    int gpu = !create(NULL,1,0,0x20,levels,3,7,NULL,&gpu_level,NULL);
    if ((driver == 1 && !gpu) || !test_d2d_hardware(d, c, gpu) ||
        !test_d3d_adapter(create, driver, d, tex) || !test_blend_state(d, c) ||
        !test_texture_views(d)) return 0;
    desc[7] = 3; desc[8] = 0; desc[9] = 0x20000;
    // Copy sRGB into its linear family without decoding the stored bytes.
    if (format == 29) desc[4] = 28;
    if (format == 91) desc[4] = 87;
    if (format == 93) desc[4] = 88;
    if (make(d,desc,NULL,&read) || !read) return 0;
    const float color[] = {.5f,.003f,.25f,.5f};
    // Linear RGB 128,1,64 becomes 188,10,137. Alpha remains linear.
    unsigned cleared = format == 29 ? 0x80890abc : format == 91 ? 0x80bc0a89 :
                       format == 93 ? 0xffbc0a89 : format == 28 ? 0x80400180 :
                       format == 88 ? 0xff800140 : 0x80800140;
    D2_FN(c,50,void,D2Object *,const float *)(c,rtv,color);
    if (D2_FN(d,39,unsigned)(d)) return 0;
    static const unsigned box[] = {7, 9, 0, 9, 11, 1};
    static const unsigned pixels[] = {0xff112233, 0xff334455, 0xdeadbeef,
                                      0xff556677, 0xff778899, 0xdeadbeef};
    static const unsigned invalid[] = {0, 0, 0, 2, 1, 2};
    void (*update)(D2Object *,D2Object *,unsigned,const unsigned *,const void *,unsigned,unsigned) =
        D2_FN(c,48,void,D2Object *,unsigned,const unsigned *,const void *,unsigned,unsigned);
    update(c,tex,0,box,pixels,12,0);
    update(c,tex,0,invalid,pixels,12,0);
    update(c,tex,1,box,pixels+1,12,0);
    update(c,tex,0,box,pixels+1,4,0);
    D2_FN(c,47,void,D2Object *,D2Object *)(c,read,tex);
    void (*copy_region)(D2Object *,D2Object *,unsigned,unsigned,unsigned,unsigned,
                        D2Object *,unsigned,const unsigned *) =
        D2_FN(c,46,void,D2Object *,unsigned,unsigned,unsigned,unsigned,D2Object *,unsigned,const unsigned *);
    copy_region(c,read,0,3,1,0,tex,0,box);
    copy_region(c,read,0,desc[0]-1,0,0,tex,0,box);
    copy_region(c,read,0,~0u,0,0,tex,0,box);
    if (D2_FN(c,14,unsigned,D2Object *,unsigned,unsigned,unsigned,void *)(c,read,0,1,0,&view) ||
        !view.data || view.pitch < desc[0] * 4) return 0;
    copy_region(c,read,0,0,0,0,tex,0,box); // Mapped destination, no write.
    for (unsigned y = 0; y < desc[1]; ++y) {
        const unsigned *row = (const unsigned *)((const char *)view.data + view.pitch*y);
        for (unsigned x = 0; x < desc[0]; ++x) {
            unsigned wanted = x >= 7 && x < 9 && y >= 9 && y < 11
                ? pixels[(y - 9) * 3 + x - 7] : cleared;
            if (x >= 3 && x < 5 && y >= 1 && y < 3)
                wanted = pixels[(y - 1) * 3 + x - 3];
            if (row[x] != wanted) return 0;
        }
    }
    D2_FN(c,15,void,D2Object *,unsigned)(c,read,0);
    D2_DROP(read); D2_DROP(rtv); D2_DROP(tex); D2_DROP(d);
    D2_FN(c,3,void,D2Object **)(c,&tmp);
    if (tmp != d) return 0;
    D2_DROP(tmp);
    if (D2_DROP(c)) return 0;
    if (format != 87) return 1;
    return WriteFile(GetStdHandle((unsigned)-11),driver == 1 ? "D3D_GPU_OK\n" : "D3D_CPU_OK\n",11,&written,NULL);
}

// A level that nothing in the system can provide gives no objects. Whether
// there is a device for it depends on the image, see docs/wxe/directx.md.
static int test_d3d_level(D3Create create, unsigned wanted) {
    D2Object *d = (void *)1, *c = (void *)1, *owner;
    unsigned level = 1, hr = create(NULL,5,0,0x20,&wanted,1,7,(void **)&d,&level,(void **)&c);
    if (hr) return hr == 0x887a0004 && !d && !c && !level;
    if (!d || !c || level != wanted || D2_FN(d,37,unsigned)(d) != wanted) return 0;
    D2_FN(c,3,void,D2Object **)(c,&owner);
    if (owner != d) return 0;
    D2_DROP(owner);
    D2_DROP(c);
    D2_DROP(d);
    return 1;
}

static int test_d3d_device(D3Create create, unsigned driver) {
    return test_d3d_format(create, driver, 28) && test_d3d_format(create, driver, 88) &&
           test_d3d_format(create, driver, 29) && test_d3d_format(create, driver, 91) &&
           test_d3d_format(create, driver, 93) && test_d3d_format(create, driver, 87);
}
