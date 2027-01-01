// SPDX-License-Identifier: MIT
#pragma once
#include "windows_video_submit.h"
#include "windows_video_readback.h"

DLL void Sleep(U);
typedef struct {
    U profile,vendor,device;
    const Payload *input;
    U count;
    const unsigned char *reference;
    U size;
} Request;

// Fail closed if enumeration does not finish or two boards match.
static Obj *select_adapter(Obj *factory,const Request *request) {
    Obj *chosen=0;
    for (U i=0;i<64;i++) {
        Obj *adapter=0;
        int hr=FN(factory,12,U,Obj **)(factory,i,&adapter);
        if ((U)hr==0x887a0002) return chosen;
        if (hr || !adapter) break;
        Adapter a;
        if (FN(adapter,10,Adapter *)(adapter,&a)) {
            release(adapter);
            break;
        }
        if (a.vendor==request->vendor && a.device==request->device && describe(adapter,&a)) {
            if (chosen) { release(adapter); break; }
            chosen=adapter;
        } else release(adapter);
    }
    release(chosen);
    return 0;
}

static int verify_picture(Obj *device,Obj *immediate,Obj *video_device,Obj *vc,const Request *r) {
    const Codec *codec=&codecs[r->profile];
    Desc desc={codec->id,128,96,codec->format};
    int supported=0;
    if (FN(video_device,13,const Guid *,U,int *)(video_device,&desc.profile,desc.format,&supported)
        || !supported) { LOG("decoder format unavailable"); return 0; }
    U n=0;
    if (FN(video_device,14,const Desc *,U *)(video_device,&desc,&n) || n>256) return 0;
    Obj *decoder=0,*surface=0,*view=0;
    for (U i=0;i<n;i++) {
        Config config;
        if (FN(video_device,15,const Desc *,U,Config *)(video_device,&desc,i,&config) ||
            config.raw!=codec->preferred_raw || !equal(&config.bitstream_encryption,&no_encrypt))
            continue;
        Obj *candidate=0;
        if (!FN(video_device,3,const Desc *,const Config *,Obj **)(video_device,&desc,&config,&candidate)
            && candidate) {
            decoder=candidate;
            break;
        }
    }
    if (!decoder) { LOG("no clear short-slice decoder"); return 0; }
    // A single independent IDR has no prior reference views.
    Texture texture={128,96,1,1,desc.format,1,0,0,0x200,0,0};
    Output output={desc.profile,1,0};
    int ok=0;
    if (FN(device,5,const Texture *,const void *,Obj **)(device,&texture,0,&surface) || !surface)
        goto done;
    if (FN(video_device,7,Obj *,const Output *,Obj **)(video_device,surface,&output,&view) || !view)
        goto done;
    if (!submit_picture(vc,decoder,view,r->input,r->count)) {
        LOG("picture submission failed");
        goto done;
    }
    ok=check_cropped(device,immediate,surface,&desc,r->reference,r->size,126,94,Sleep);
    if (!ok) LOG("picture readback incomplete or mismatched");
done:
    release(view);
    release(surface);
    release(decoder);
    return ok;
}
