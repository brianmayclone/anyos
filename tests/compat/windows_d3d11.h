// SPDX-License-Identifier: MIT
// Use only the Win64 SDK ABI for the device, texture and readback.
IMPORT uintptr_t GetStdHandle(unsigned);
IMPORT int WriteFile(uintptr_t, const void *, unsigned, unsigned *, void *);
typedef unsigned (*D3Create)(void *, unsigned, uintptr_t, unsigned, const unsigned *,
                             unsigned, unsigned, void **, unsigned *, void **);
static int test_d3d_device(D3Create create, unsigned driver) {
    static const unsigned levels[] = {0xb000, 0xa000, 0x9100};
    static const unsigned device_id[] = {0xdb6f6ddb,0x4e88ac77,0x9d815382,0x40f1bbf9};
    struct Mapped { void *data; unsigned pitch, depth; } view;
    unsigned desc[11];
    for (unsigned i=0;i<11;++i) desc[i]=0;
    desc[0]=driver == 1 ? 2048 : 259; desc[1]=driver == 1 ? 2048 : 145; desc[2]=desc[3]=desc[5]=1; desc[4]=87; desc[8]=0x20;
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
    if (D2_FN(d,29,unsigned,unsigned,unsigned *)(d,87,&support) || !(support & 0x4000))
        return 0;
    unsigned (*make)(D2Object *,const unsigned *,void *,D2Object **) =
        D2_FN(d,5,unsigned,const unsigned *,void *,D2Object **);
    if (make(d,desc,NULL,&tex) || !tex ||
        D2_FN(d,9,unsigned,D2Object *,void *,D2Object **)(d,tex,NULL,&rtv) || !rtv)
        return 0;
    desc[7] = 3; desc[8] = 0; desc[9] = 0x20000;
    if (make(d,desc,NULL,&read) || !read) return 0;
    const float color[] = {1,0,1,1};
    D2_FN(c,50,void,D2Object *,const float *)(c,rtv,color);
    if (D2_FN(d,39,unsigned)(d)) return 0;
    D2_FN(c,47,void,D2Object *,D2Object *)(c,read,tex);
    if (D2_FN(c,14,unsigned,D2Object *,unsigned,unsigned,unsigned,void *)(c,read,0,1,0,&view) ||
        !view.data || view.pitch < desc[0] * 4) return 0;
    for (unsigned y = 0; y < desc[1]; ++y) {
        const unsigned *row = (const unsigned *)((const char *)view.data + view.pitch*y);
        for (unsigned x = 0; x < desc[0]; ++x)
            if (row[x] != 0xffff00ff) return 0;
    }
    D2_FN(c,15,void,D2Object *,unsigned)(c,read,0);
    D2_DROP(read); D2_DROP(rtv); D2_DROP(tex); D2_DROP(d);
    D2_FN(c,3,void,D2Object **)(c,&tmp);
    if (tmp != d) return 0;
    D2_DROP(tmp);
    if (D2_DROP(c)) return 0;
    return WriteFile(GetStdHandle((unsigned)-11),driver == 1 ? "D3D_GPU_OK\n" : "D3D_CPU_OK\n",11,&written,NULL);
}
