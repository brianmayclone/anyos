// SPDX-License-Identifier: MIT
#pragma once
#include "windows_video_submit.h"
#include "windows_video_readback.h"

DLL void Sleep(U);
enum { AVC_FRAMES=19, AVC_BUFFERS=4, NV12_FRAME=128*96*3/2 };
typedef struct {
    U profile,vendor,device;
    const Payload *input;
    U buffers,frames;
    const unsigned char *reference;
    U frame_size;
    Q luid;
} Request;

static int verify_picture(Obj *device,Obj *immediate,Obj *video_device,Obj *vc,const Request *r) {
    const Codec *codec=&codecs[r->profile];
    Desc desc={codec->id,128,96,codec->format};
    int supported=0;
    if (FN(video_device,13,const Guid *,U,int *)(video_device,&desc.profile,desc.format,&supported)
        || !supported) { LOG("decoder format unavailable"); return 0; }
    U n=0;
    if (FN(video_device,14,const Desc *,U *)(video_device,&desc,&n) || n>256) return 0;
    Obj *decoder=0,*surface=0,*views[2]={0,0};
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
    U layers=r->frames==1 ? 1 : 2;
    Texture texture={128,96,1,layers,desc.format,1,0,0,0x200,0,0};
    int ok=0;
    if (FN(device,5,const Texture *,const void *,Obj **)(device,&texture,0,&surface) || !surface)
        goto done;
    // Create in index order before BeginFrame so DXVA surface numbers
    // correspond to these views for the full lifetime of the decoder.
    for (U i=0;i<layers;i++) {
        Output output={desc.profile,1,i};
        if (FN(video_device,7,Obj *,const Output *,Obj **)(video_device,surface,&output,&views[i])
            || !views[i]) goto done;
    }
    for (U i=0;i<r->frames;i++) {
        U layer=i%layers;
        const Payload *parts=r->input+i*r->buffers;
        if (!submit_picture(vc,decoder,views[layer],parts,r->buffers)) {
            VALUE("picture submission failed at",i);
            goto done;
        }
        // Confirm this frame before reusing a surface or submitting its successor.
        if (!check_layer(device,immediate,surface,&desc,r->reference+i*r->frame_size,
                         r->frame_size,layers==1 ? 126 : 128,layers==1 ? 94 : 96,Sleep,layers,layer)) {
            VALUE("picture readback incomplete or mismatched at",i);
            goto done;
        }
    }
    ok=1;
done:
    release(views[1]);
    release(views[0]);
    release(surface);
    release(decoder);
    return ok;
}
