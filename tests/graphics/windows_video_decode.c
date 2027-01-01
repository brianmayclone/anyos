// SPDX-License-Identifier: MIT
// Win64 DXGI 1.1 + D3D11 Video capability probe. No stream submission.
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
typedef struct { Guid encryption[3]; U options[12]; W minimum,specific; } Config;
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

static const Guid factory1 = {0x770aae78,0xf26f,0x4dba,{0xa8,0x29,0x25,0x3c,0x83,0xd1,0xb3,0x87}};
static const Guid adapter1 = {0x29038f61,0x3839,0x4626,{0x91,0xfd,0x08,0x68,0x79,0x01,0x1a,0x05}};
static const Guid dxgi = {0x54ec77fa,0x1377,0x44e6,{0x8c,0x32,0x88,0xfd,0x5f,0x44,0xc8,0x4c}};
static const Guid video = {0x10ec4d5b,0x975a,0x4689,{0xb9,0xe4,0xd0,0xaa,0xc3,0x0f,0xe3,0x33}};
typedef struct { const char *name; Guid id; U format; } Codec;
static const Codec codecs[] = {
    {"H264_VLD_NOFGT NV12", {0x1b81be68,0xa0c7,0x11d3,{0xb9,0x84,0,0xc0,0x4f,0x2e,0x73,0xc5}},103},
    {"HEVC_MAIN NV12", {0x5b11d51b,0x2f4c,0x4452,{0xbc,0xc3,9,0xf2,0xa1,0x16,0x0c,0xc0}},103},
    {"HEVC_MAIN10 P010", {0x107af0e0,0xef1a,0x4d19,{0xab,0xa8,0x67,0xa1,0x63,7,0x3d,0x13}},104}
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
static int query(Obj *o,const Guid *id,Obj **out,const char *label) {
    int hr=FN(o,0,const Guid *,Obj **)(o,id,out);
    if (hr==0 && *out) return 1;
    VALUE(label,hr);
    return 0;
}
static int equal(const Guid *a,const Guid *b) {
    for (U i=0;i<sizeof(Guid);i++)
        if (((const unsigned char *)a)[i]!=((const unsigned char *)b)[i]) return 0;
    return 1;
}

static int decoder(Obj *v,const Codec *codec,U count) {
    LOG(codec->name);
    U i;
    for (i=0;i<count;i++) {
        Guid id;
        int hr=FN(v,12,U,Guid *)(v,i,&id);
        if (hr) { VALUE("GetVideoDecoderProfile failed",hr); return 0; }
        if (equal(&id,&codec->id)) break;
    }
    if (i==count) { LOG("profile absent"); return 0; }
    int supported=0;
    int hr=FN(v,13,const Guid *,U,int *)(v,&codec->id,codec->format,&supported);
    if (hr || !supported) { VALUE("CheckVideoDecoderFormat unavailable hr",hr); return 0; }
    Desc desc={codec->id,1920,1080,codec->format};
    U configs=0;
    hr=FN(v,14,const Desc *,U *)(v,&desc,&configs);
    if (hr) { VALUE("GetVideoDecoderConfigCount failed",hr); return 0; }
    VALUE("1920x1080 configs",configs);
    if (configs>256) { LOG("config limit exceeded"); return 0; }
    for (i=0;i<configs;i++) {
        Config config;
        hr=FN(v,15,const Desc *,U,Config *)(v,&desc,i,&config);
        if (hr) { VALUE("GetVideoDecoderConfig failed",hr); continue; }
        Obj *d=0;
        hr=FN(v,3,const Desc *,const Config *,Obj **)(v,&desc,&config,&d);
        if (!hr && d) {
            VALUE("CreateVideoDecoder succeeded config",i);
            release(d);
            return 1;
        }
        VALUE("CreateVideoDecoder unavailable hr",hr);
    }
    return 0;
}

static int describe(Obj *adapter,Adapter *a) {
    int hr=FN(adapter,10,Adapter *)(adapter,a);
    if (hr) { VALUE("GetDesc1 failed",hr); return 0; }
    VALUE("vendor",a->vendor);
    VALUE("device",a->device);
    VALUE("LUID high",a->luid>>32);
    VALUE("LUID low",a->luid);
    if (a->flags & 3) { LOG("remote or software adapter skipped"); return 0; }
    if (!a->vendor || !a->device || !a->luid ||
        (a->vendor==0x1414 && a->device==0x8c)) {
        LOG("unidentified or basic renderer skipped");
        return 0;
    }
    return 1;
}

static int probe(CreateDevice create,Obj *adapter) {
    Adapter wanted,actual;
    if (!describe(adapter,&wanted)) return 0;
    Obj *device=0,*dx=0,*own=0,*one=0,*v=0;
    U level=0;
    int made=0;
    // Explicit adapter, UNKNOWN driver type, VIDEO_SUPPORT, SDK version 7.
    int hr=create(adapter,0,0,0x800,0,0,7,&device,&level,0);
    if (hr || !device) { VALUE("D3D11CreateDevice unavailable hr",hr); goto end; }
    VALUE("feature level",level);
    if (!query(device,&dxgi,&dx,"IDXGIDevice unavailable hr")) goto end;
    hr=FN(dx,7,Obj **)(dx,&own);
    if (hr || !own) { VALUE("GetAdapter unavailable hr",hr); goto end; }
    if (!query(own,&adapter1,&one,"IDXGIAdapter1 unavailable hr") || !describe(one,&actual)) goto end;
    if (wanted.luid!=actual.luid || wanted.vendor!=actual.vendor || wanted.device!=actual.device) {
        LOG("adapter changed");
        goto end;
    }
    // WXE can retry device creation with the processor on a card failure.
    void *wxe=GetModuleHandleA("wxegdi.dll");
    if (wxe) {
        int (*card)(void)=(int (*)(void))GetProcAddress(wxe,"WxeVulkanCard");
        if (!card || !card()) { LOG("WXE card path inactive or unknown"); goto end; }
    }
    if (!query(device,&video,&v,"ID3D11VideoDevice unavailable hr")) goto end;
    U count=((U (*)(Obj *))v->vt[11])(v);
    VALUE("profile count",count);
    if (count>1024) { LOG("profile limit exceeded"); goto end; }
    for (U i=0;i<sizeof(codecs)/sizeof(*codecs);i++) made|=decoder(v,&codecs[i],count);
end:
    release(v); release(one); release(own); release(dx); release(device);
    return made;
}

static int run(void) {
    void *d=LoadLibraryA("dxgi.dll"),*t=LoadLibraryA("d3d11.dll");
    CreateFactory factory=d ? (CreateFactory)GetProcAddress(d,"CreateDXGIFactory1") : 0;
    CreateDevice create=t ? (CreateDevice)GetProcAddress(t,"D3D11CreateDevice") : 0;
    if (!factory) { LOG("CreateDXGIFactory1 missing"); return 0; }
    if (!create) { LOG("D3D11CreateDevice missing"); return 0; }
    Obj *f=0;
    int hr=factory(&factory1,&f);
    if (hr || !f) { VALUE("CreateDXGIFactory1 unavailable hr",hr); return 0; }
    int made=0;
    for (U i=0;i<64;i++) {
        Obj *adapter=0;
        hr=FN(f,12,U,Obj **)(f,i,&adapter);
        if ((U)hr==0x887a0002) { LOG("end of adapters"); break; }
        if (hr || !adapter) { VALUE("EnumAdapters1 unavailable hr",hr); break; }
        VALUE("adapter",i);
        made|=probe(create,adapter);
        release(adapter);
    }
    release(f);
    return made;
}
void mainCRTStartup(void) {
    int made=run();
    LOG(made ? "created decoded=0" : "unavailable decoded=0");
    ExitProcess(made ? 0 : 1);
}
