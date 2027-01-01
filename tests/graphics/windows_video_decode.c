// SPDX-License-Identifier: MIT
// Win64 DXGI 1.1 + D3D11 Video probe. Only the diagnostic service can submit a picture.
#include "windows_video_adapter.h"

static const Guid factory1 = {0x770aae78,0xf26f,0x4dba,{0xa8,0x29,0x25,0x3c,0x83,0xd1,0xb3,0x87}};
static const Guid adapter1 = {0x29038f61,0x3839,0x4626,{0x91,0xfd,0x08,0x68,0x79,0x01,0x1a,0x05}};
static const Guid dxgi = {0x54ec77fa,0x1377,0x44e6,{0x8c,0x32,0x88,0xfd,0x5f,0x44,0xc8,0x4c}};
static const Guid context = {0x61f21c45,0x3c0e,0x4a74,{0x9c,0xea,0x67,0x10,0x0d,0x9a,0xd5,0xe4}};
static const Guid video = {0x10ec4d5b,0x975a,0x4689,{0xb9,0xe4,0xd0,0xaa,0xc3,0x0f,0xe3,0x33}};

static int query(Obj *o,const Guid *id,Obj **out,const char *label) {
    int hr=FN(o,0,const Guid *,Obj **)(o,id,out);
    if (hr==0 && *out) return 1;
    VALUE(label,hr);
    return 0;
}

static int decoder(Obj *device,Obj *v,const Codec *codec,U count) {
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
    return try_configs(device,v,codec,&desc,configs);
}

static int describe(Obj *adapter,Adapter *a) {
    int hr=FN(adapter,10,Adapter *)(adapter,a);
    if (hr) { VALUE("GetDesc1 failed",hr); return 0; }
    VALUE("vendor",a->vendor);
    VALUE("device",a->device);
    VALUE("LUID high",a->luid>>32);
    VALUE("LUID low",a->luid);
    if (!hardware_adapter(a)) {
        LOG((a->flags&3) ? "remote or software adapter skipped" : "unidentified or basic renderer skipped");
        return 0;
    }
    return 1;
}

#ifdef ANYOS_D3D11_IDR
#include "windows_video_idr.h"
#else
typedef void Request;
#endif

static int probe(CreateDevice create,Obj *adapter,const Request *request) {
    Adapter wanted,actual;
    if (!describe(adapter,&wanted)) return 0;
#ifdef ANYOS_D3D11_IDR
    if (!same_adapter(&wanted,request->vendor,request->device,request->luid)) {
        LOG("adapter changed since enumeration");
        return 0;
    }
#else
    (void)request;
#endif
    Obj *device=0,*dx=0,*own=0,*one=0,*v=0,*immediate=0,*vc=0;
    U level=0;
    int made=0;
    // Explicit adapter, UNKNOWN driver type, VIDEO_SUPPORT, SDK version 7.
    int hr=create(adapter,0,0,0x800,0,0,7,&device,&level,&immediate);
    if (hr || !device) { VALUE("D3D11CreateDevice unavailable hr",hr); goto end; }
    VALUE("feature level",level);
    if (!query(device,&dxgi,&dx,"IDXGIDevice unavailable hr")) goto end;
    hr=FN(dx,7,Obj **)(dx,&own);
    if (hr || !own) { VALUE("GetAdapter unavailable hr",hr); goto end; }
    if (!query(own,&adapter1,&one,"IDXGIAdapter1 unavailable hr") || !describe(one,&actual)) goto end;
    if (!same_adapter(&actual,wanted.vendor,wanted.device,wanted.luid)) {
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
    if (!immediate) { LOG("immediate context missing"); goto end; }
    if (!query(immediate,&context,&vc,"ID3D11VideoContext unavailable hr")) goto end;
    U count=((U (*)(Obj *))v->vt[11])(v);
    VALUE("profile count",count);
    if (count>1024) { LOG("profile limit exceeded"); goto end; }
#ifdef ANYOS_D3D11_IDR
    made=verify_picture(device,immediate,v,vc,request);
#else
    for (U i=0;i<sizeof(codecs)/sizeof(*codecs);i++) made|=decoder(device,v,&codecs[i],count);
#endif
end:
    release(vc); release(immediate); release(v); release(one); release(own); release(dx); release(device);
    return made;
}

#ifdef ANYOS_D3D11_IDR
int anyos_d3d11_test(U profile,U vendor,U device,const Payload *input,U count,
                     const unsigned char *reference,U size) {
    if (profile>=3 || !vendor || !device || !reference || !input) return 0;
    U buffers=profile ? HEVC_BUFFERS : AVC_BUFFERS;
    U frames=1;
    if (count!=buffers) {
        if (!profile) frames=count==AVC_REPLAY_FRAMES*AVC_BUFFERS ? AVC_REPLAY_FRAMES : AVC_FRAMES;
        else if (count==HEVC_RESTART_FRAMES*HEVC_BUFFERS) frames=HEVC_RESTART_FRAMES;
        else frames=count==HEVC_CRA_FRAMES*HEVC_BUFFERS ? HEVC_CRA_FRAMES : HEVC_FRAMES;
    }
    U avc_pixels=frames==1 ? AVC_VISIBLE_WIDTH*AVC_VISIBLE_HEIGHT : AVC_WIDTH*AVC_HEIGHT;
    U frame_size=profile ? HEVC_SAMPLES*(profile==2 ? 2u : 1u) : avc_pixels*3/2;
    if (count!=frames*buffers || size!=frames*frame_size) return 0;
    if (!profile && !avc_chain(input,frames)) return 0;
    for (U i=0;i<frames;i++) {
        const Payload *parts=input+i*buffers;
        if (!valid_picture(parts,buffers)) return 0;
        if (profile && !hevc_layout(parts,profile)) return 0;
        if (!profile) {
            // valid_picture bounds every short control and its start code.
            U expected=i%AVC_FRAMES ? 1 : 5;
            for (U j=0;j<parts[2].size;j+=10) {
                U nal=parts[3].data[read_le32(parts[2].data+j)+3];
                if ((nal&0x9f)!=expected || !(nal&0x60)) return 0;
            }
        }
    }
    U layers=frames==1 ? 1 : 2;
    if (profile && !hevc_layers(input,frames,&layers)) return 0;
    Request request={profile,vendor,device,input,buffers,frames,layers,reference,frame_size,0};
#else
static int run(void) {
#endif
    void *d=LoadLibraryA("dxgi.dll"),*t=LoadLibraryA("d3d11.dll");
    CreateFactory factory=d ? (CreateFactory)GetProcAddress(d,"CreateDXGIFactory1") : 0;
    CreateDevice create=t ? (CreateDevice)GetProcAddress(t,"D3D11CreateDevice") : 0;
    if (!factory) { LOG("CreateDXGIFactory1 missing"); return 0; }
    if (!create) { LOG("D3D11CreateDevice missing"); return 0; }
    Obj *f=0;
    int hr=factory(&factory1,&f);
    if (hr || !f) { VALUE("CreateDXGIFactory1 unavailable hr",hr); return 0; }
    int made=0;
#ifdef ANYOS_D3D11_IDR
    Obj *selected=select_adapter(f,vendor,device,&request.luid);
    if (selected) made=probe(create,selected,&request);
    else LOG("no unique hardware adapter");
    release(selected);
#else
    for (U i=0;i<64;i++) {
        Obj *adapter=0;
        hr=FN(f,12,U,Obj **)(f,i,&adapter);
        if ((U)hr==0x887a0002) { LOG("end of adapters"); break; }
        if (hr || !adapter) { VALUE("EnumAdapters1 unavailable hr",hr); break; }
        VALUE("adapter",i);
        made|=probe(create,adapter,0);
        release(adapter);
    }
#endif
    release(f);
    return made;
}
#ifndef ANYOS_D3D11_IDR
void mainCRTStartup(void) {
    int made=run();
    LOG(made ? "created decoded=0" : "unavailable decoded=0");
    ExitProcess(made ? 0 : 1);
}
#endif
