// SPDX-License-Identifier: MIT
#pragma once
// Shared Win64 D3D11 Video output probe and model ABI.
// ABI definitions follow dxgi.h and d3d11.h. No SDK or CRT dependency.
typedef unsigned U;
typedef unsigned short W;
typedef unsigned long long Q;
typedef struct { U a; W b,c; unsigned char d[8]; } Guid;
typedef struct { void **vt; } Obj;
typedef struct {
    W name[128];
    U vendor, device, subsystem, revision;
    Q video, system, shared, luid;
    U flags;
} Adapter;
typedef struct { Guid profile; U width,height,format; } Desc;
typedef struct { U width,height,mips,layers,format,samples,quality,usage,bind,cpu,misc; } Texture;
typedef struct { Guid profile; U dimension,layer; } Output;
_Static_assert(sizeof(Texture)==44 && sizeof(Output)==24, "Win64 decoder output ABI");
typedef struct { Guid bitstream_encryption,other_encryption[2]; U raw,options[11]; W minimum,specific; } Config;
_Static_assert(sizeof(Adapter)==312 && sizeof(Desc)==28 && sizeof(Config)==100, "Win64 ABI");

#define DLL __declspec(dllimport)
DLL void ExitProcess(U);
DLL void *GetStdHandle(U);
DLL int WriteFile(void *,const void *,U,U *,void *);
DLL void *LoadLibraryA(const char *);
DLL void *GetModuleHandleA(const char *);
DLL void *GetProcAddress(void *,const char *);
typedef int (*CreateFactory)(const Guid *,Obj **);
typedef int (*CreateDevice)(Obj *,U,void *,U,const U *,U,U,Obj **,U *,Obj **);

static const Guid no_encrypt = {0x1b81bed0,0xa0c7,0x11d3,{0xb9,0x84,0,0xc0,0x4f,0x2e,0x73,0xc5}};
typedef struct { const char *name; Guid id; U format,preferred_raw; } Codec;
static const Codec codecs[] = {
    {"H264_VLD_NOFGT NV12", {0x1b81be68,0xa0c7,0x11d3,{0xb9,0x84,0,0xc0,0x4f,0x2e,0x73,0xc5}},103,2},
    {"HEVC_MAIN NV12", {0x5b11d51b,0x2f4c,0x4452,{0xbc,0xc3,9,0xf2,0xa1,0x16,0x0c,0xc0}},103,1},
    {"HEVC_MAIN10 P010", {0x107af0e0,0xef1a,0x4d19,{0xab,0xa8,0x67,0xa1,0x63,7,0x3d,0x13}},104,1}
};

static void line(const char *text, int number, U value) {
    char buf[128];
    U n=0,done;
    for (const char *p="VIDEO11 "; *p;) buf[n++]=*p++;
    while (*text && n<110) buf[n++]=*text++;
    if (number) {
        buf[n++]=' ';
        buf[n++]='0';
        buf[n++]='x';
        for (U i=8; i--;) buf[n++]="0123456789abcdef"[(value>>(4*i))&15];
    }
    buf[n++]='\n';
    WriteFile(GetStdHandle((U)-11),buf,n,&done,0);
}
#define LOG(msg) line(msg,0,0)
#define VALUE(msg,x) line(msg,1,(U)(x))
// Vtable slots include IUnknown. Use the actual signature of each method.
#define FN(o,n,...) ((int (*)(Obj *,__VA_ARGS__))((o)->vt[n]))
static void release(Obj *o) {
    if (o) ((U (*)(Obj *))o->vt[2])(o);
}
static int equal(const Guid *a,const Guid *b) {
    for (U i=0;i<sizeof(Guid);i++)
        if (((const unsigned char *)a)[i]!=((const unsigned char *)b)[i]) return 0;
    return 1;
}

// Probe one output surface only. A playback pool may require more slices.
static int output_view(Obj *device,Obj *v,const Desc *desc) {
    Texture texture={desc->width,desc->height,1,1,desc->format,1,0,0,0x200,0,0};
    Output output={desc->profile,1,0};
    Obj *surface=0,*view=0;
    int hr=FN(device,5,const Texture *,const void *,Obj **)(device,&texture,0,&surface);
    if (hr || !surface) {
        VALUE("CreateTexture2D decoder output unavailable hr",hr);
        return 0;
    }
    hr=FN(v,7,Obj *,const Output *,Obj **)(v,surface,&output,&view);
    int ok=!hr && view;
    if (ok) release(view);
    else VALUE("CreateVideoDecoderOutputView unavailable hr",hr);
    release(surface);
    return ok;
}

// Only clear bitstreams. H.264 prefers short slice control (2) and
// can use long slice control (1). HEVC accepts only 1 in this probe.
static int try_configs(Obj *device,Obj *v,const Codec *codec,const Desc *desc,U count) {
    if (count>256) { LOG("config limit exceeded"); return 0; }
    for (U raw=codec->preferred_raw; raw; raw--) {
        for (U i=0;i<count;i++) {
            Config config;
            int hr=FN(v,15,const Desc *,U,Config *)(v,desc,i,&config);
            if (hr) { VALUE("GetVideoDecoderConfig failed",hr); continue; }
            if (config.raw!=raw || !equal(&config.bitstream_encryption,&no_encrypt)) continue;
            Obj *d=0;
            hr=FN(v,3,const Desc *,const Config *,Obj **)(v,desc,&config,&d);
            if (hr || !d) { VALUE("CreateVideoDecoder unavailable hr",hr); continue; }
            VALUE("CreateVideoDecoder succeeded config",i);
            VALUE("ConfigBitstreamRaw",raw);
            VALUE("minimum render targets",config.minimum);
            int ready=output_view(device,v,desc);
            release(d);
            if (ready) { LOG("decoder output view created"); return 1; }
        }
    }
    LOG("no usable clear decoder configuration");
    return 0;
}
