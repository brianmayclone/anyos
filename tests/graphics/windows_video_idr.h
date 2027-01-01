// SPDX-License-Identifier: MIT
#pragma once
#include "windows_video_submit.h"
#include "windows_video_readback.h"

DLL void Sleep(U);
enum {
    AVC_FRAMES=19, AVC_REPLAY_FRAMES=2*AVC_FRAMES, AVC_BUFFERS=4,
    HEVC_FRAMES=13, HEVC_CRA_FRAMES=5,
    HEVC_RESTART_FRAMES=HEVC_FRAMES+HEVC_CRA_FRAMES, HEVC_BUFFERS=3,
    HEVC_WIDTH=320, HEVC_HEIGHT=192, HEVC_SAMPLES=HEVC_WIDTH*HEVC_HEIGHT*3/2,
    AVC_WIDTH=128, AVC_HEIGHT=96, AVC_VISIBLE_WIDTH=126, AVC_VISIBLE_HEIGHT=94
};
typedef struct {
    U profile,vendor,device;
    const Payload *input;
    U buffers,frames,layers;
    const unsigned char *reference;
    U frame_size;
    Q luid;
} Request;

static U read_le32(const unsigned char *p) {
    return p[0] | (U)p[1]<<8 | (U)p[2]<<16 | (U)p[3]<<24;
}

static U read_le16(const unsigned char *p) {
    return p[0] | (U)p[1]<<8;
}

// DXVA stores the coded extent in minimum coding blocks. These HEVC
// fixtures have no crop, and the two depth fields must match NV12 or P010.
static inline int hevc_layout(const Payload *picture,U profile) {
    const unsigned char *p=picture->data;
    if (!p || picture->size!=232 || p[8]>3 || p[9]>3-p[8]) return 0;
    U block=8u<<p[8],depth=profile==2 ? 2 : 0;
    return read_le16(p)*block==HEVC_WIDTH && read_le16(p+2)*block==HEVC_HEIGHT &&
           (read_le16(p+4)&0x1ff)==(1u | (depth<<3) | (depth<<6));
}

// The IDR restarts frame_num and field order counts, but the same decoder
// keeps alternating surfaces and advancing feedback across both passes.
static inline int avc_chain(const Payload *input,U frames) {
    if (!input || (frames!=1 && frames!=AVC_FRAMES && frames!=AVC_REPLAY_FRAMES)) return 0;
    for (U i=0;i<frames;i++,input+=AVC_BUFFERS) {
        const unsigned char *p=input->data;
        if (input->type || !p || input->size!=1040) return 0;
        // Match the coded NV12 texture, before applying the IDR crop.
        if (read_le16(p)!=AVC_WIDTH/16-1 || read_le16(p+2)!=AVC_HEIGHT/16-1 ||
            (p[6]&0x7f)!=0x50 || (p[7]&0x18)!=0x18 || p[8] || p[9]) return 0;
        // The isolated IDR carries its POC explicitly. Both chain fixtures
        // derive POC from the four-bit frame number and use one reference.
        if (frames==1) {
            if (!p[5] || p[5]>16 || p[216]>12 || p[217] || p[218]>12) return 0;
        } else if (p[5]!=1 || p[216] || p[217]!=2 || p[218]) return 0;
        U local=i%AVC_FRAMES;
        if (p[4]!=i%2 || (p[7]>>7)!=(local==0) ||
            read_le32(p+12)!=i+1 || read_le32(p+32)!=2*local || read_le32(p+36)!=2*local ||
            read_le32(p+208)!=(local ? 3u : 0u) || read_le16(p+212) ||
            read_le16(p+214)!=local%16) return 0;
        for (U j=0;j<16;j++) {
            int previous=local && !j;
            U poc=previous ? 2*(local-1) : 0;
            if (p[16+j]!=(previous ? (i-1)%2 : 0xffu) ||
                read_le32(p+40+8*j)!=poc || read_le32(p+44+8*j)!=poc ||
                read_le16(p+176+2*j)!=(previous ? (local-1)%16 : 0)) return 0;
        }
    }
    return 1;
}

// Validate the entire sequence before selecting an adapter. RefPicList holds
// surface numbers, while the two short-term sets index that list. Pictures
// retained for a later frame need not appear in either active set.
static int hevc_layers(const Payload *input,U frames,U *layers) {
    U count=0,available=0,poc[MAX_VIDEO_LAYERS];
    if (!input || !layers || (frames!=1 && frames!=HEVC_FRAMES && frames!=HEVC_CRA_FRAMES &&
        frames!=HEVC_RESTART_FRAMES)) return 0;
    for (U i=0;i<frames;i++,input+=HEVC_BUFFERS) {
        const unsigned char *p=input->data;
        if (input->type || !p || input->size!=232) return 0;
        // Only submitted pictures consume feedback IDs. The replay CRA stays
        // in this session, while a standalone CRA starts with feedback 1.
        if (read_le32(p+228)!=i+1) return 0;
        if (frames==1 && (p[6] || read_le32(p+120))) return 0;
        if (!i) count=1u+p[7];
        if (!i || i==HEVC_FRAMES) {
            // Restart with an empty logical DPB but keep the decoder, its
            // surface array and feedback numbering for both segments.
            int cra=frames==HEVC_CRA_FRAMES || i==HEVC_FRAMES;
            if (p[30]!=(cra ? 5 : 7)) return 0;
            available=0;
        }
        if (count>MAX_VIDEO_LAYERS || count!=1u+p[7] || p[6]>=count) return 0;
        U next=1u<<p[6];
        for (U j=0;j<15;j++) {
            U ref=p[124+j];
            if (ref==0xff) continue;
            if (ref>=count || !(available & (1u<<ref)) || (next & (1u<<ref)) ||
                read_le32(p+140+4*j)!=poc[ref]) return 0;
            next|=1u<<ref;
        }
        U used=0;
        for (U j=200;j<224;j++) {
            U index=p[j];
            if (index==0xff) continue;
            if (j>=216 || index>=15 || p[124+index]==0xff || (used & (1u<<index))) return 0;
            used|=1u<<index;
        }
        poc[p[6]]=read_le32(p+120);
        available=next;
    }
    // A standalone IDR only writes layer zero, regardless of SPS capacity.
    *layers=frames==1 ? 1 : count;
    return 1;
}

// These fixtures use contiguous short controls, with the last slice including
// the padding up to the decoder's 128-byte boundary.
static inline int valid_picture(const Payload *parts,U count) {
    if (!parts || (count!=AVC_BUFFERS && count!=HEVC_BUFFERS)) return 0;
    for (U i=0;i<count;i++)
        if (!parts[i].data || !parts[i].size || parts[i].size>65536) return 0;
    if (parts[0].type || parts[0].size!=(count==AVC_BUFFERS ? 1040u : 232u) ||
        (count==AVC_BUFFERS && (parts[1].type!=4 || parts[1].size!=224))) return 0;
    const Payload *controls=parts+count-2,*stream=controls+1;
    if (controls->type!=5 || controls->size%10 || stream->type!=6 || stream->size%128) return 0;
    U offset=0;
    for (U i=0;i<controls->size;i+=10) {
        const unsigned char *entry=controls->data+i;
        U length=read_le32(entry+4);
        if (read_le32(entry)!=offset || length<4 || length>stream->size-offset ||
            entry[8] || entry[9] || stream->data[offset] || stream->data[offset+1] ||
            stream->data[offset+2]!=1) return 0;
        offset+=length;
    }
    return offset==stream->size;
}

static inline void report_submission(SubmitResult result) {
    switch (result.stage) {
        case SUB_BEGIN: VALUE("DecoderBeginFrame hr",result.hr); break;
        case SUB_GET: VALUE("GetDecoderBuffer hr",result.hr); break;
        case SUB_NULL: LOG("GetDecoderBuffer returned null"); break;
        case SUB_SHORT: LOG("decoder buffer too small"); break;
        case SUB_RELEASE: break; // reported below, including cleanup failures
        case SUB_SUBMIT: VALUE("SubmitDecoderBuffers hr",result.hr); break;
        case SUB_END: break; // reported below, including cleanup failures
        default: LOG("invalid picture submission"); break;
    }
    if (result.required) {
        VALUE("buffer type",result.type);
        VALUE("required bytes",result.required);
        if (result.stage!=SUB_GET) VALUE("available bytes",result.capacity);
    }
    if (result.release_hr) VALUE("ReleaseDecoderBuffer hr",result.release_hr);
    if (result.end_hr) VALUE("DecoderEndFrame hr",result.end_hr);
}

static inline int verify_picture(Obj *device,Obj *immediate,Obj *video_device,Obj *vc,const Request *r) {
    const Codec *codec=&codecs[r->profile];
    Desc desc={codec->id,r->profile ? HEVC_WIDTH : AVC_WIDTH,
               r->profile ? HEVC_HEIGHT : AVC_HEIGHT,codec->format};
    int cropped=!r->profile && r->frames==1;
    U width=cropped ? AVC_VISIBLE_WIDTH : desc.width;
    U height=cropped ? AVC_VISIBLE_HEIGHT : desc.height;
    int supported=0;
    int hr=FN(video_device,13,const Guid *,U,int *)(video_device,&desc.profile,desc.format,&supported);
    if (hr) { VALUE("CheckVideoDecoderFormat failed hr",hr); return 0; }
    if (!supported) { LOG("decoder format unsupported"); return 0; }
    U n=0;
    hr=FN(video_device,14,const Desc *,U *)(video_device,&desc,&n);
    if (hr) { VALUE("GetVideoDecoderConfigCount failed hr",hr); return 0; }
    if (!n) { LOG("no decoder configurations"); return 0; }
    if (n>256) { VALUE("decoder config limit exceeded",n); return 0; }
    Obj *decoder=0,*surface=0,*views[MAX_VIDEO_LAYERS];
    U created=0;
    const char *failure=0;
    int last_hr=0;
    for (U i=0;i<n;i++) {
        Config config;
        hr=FN(video_device,15,const Desc *,U,Config *)(video_device,&desc,i,&config);
        if (hr) {
            failure="GetVideoDecoderConfig failed hr";
            last_hr=hr;
            continue;
        }
        if (config.raw!=codec->preferred_raw || !equal(&config.bitstream_encryption,&no_encrypt))
            continue;
        Obj *candidate=0;
        hr=FN(video_device,3,const Desc *,const Config *,Obj **)(video_device,&desc,&config,&candidate);
        if (!hr && candidate) {
            decoder=candidate;
            break;
        }
        failure=hr ? "CreateVideoDecoder failed hr" : "CreateVideoDecoder returned null hr";
        last_hr=hr;
    }
    if (!decoder) {
        if (failure) VALUE(failure,last_hr);
        else LOG("no clear short-slice decoder configuration");
        return 0;
    }
    U layers=r->layers;
    Texture texture={desc.width,desc.height,1,layers,desc.format,1,0,0,0x200,0,0};
    int ok=0;
    hr=FN(device,5,const Texture *,const void *,Obj **)(device,&texture,0,&surface);
    if (hr || !surface) {
        VALUE(hr ? "CreateTexture2D failed hr" : "CreateTexture2D returned null hr",hr);
        goto done;
    }
    // Create in index order before BeginFrame so DXVA surface numbers
    // correspond to these views for the full lifetime of the decoder.
    for (U i=0;i<layers;i++) {
        Output output={desc.profile,1,i};
        views[i]=0;
        hr=FN(video_device,7,Obj *,const Output *,Obj **)(video_device,surface,&output,&views[i]);
        if (hr || !views[i]) {
            VALUE(hr ? "CreateVideoDecoderOutputView failed hr" :
                       "CreateVideoDecoderOutputView returned null hr",hr);
            goto done;
        }
        created++;
    }
    for (U i=0;i<r->frames;i++) {
        const Payload *parts=r->input+i*r->buffers;
        U layer=r->profile && r->frames>1 ? parts[0].data[6] : i%layers;
        if (layer>=layers) goto done;
        SubmitResult result=submit_picture(vc,decoder,views[layer],parts,r->buffers);
        if (result.stage!=SUB_OK) {
            report_submission(result);
            VALUE("picture submission failed at",i);
            goto done;
        }
        // Confirm this frame before reusing a surface or submitting its successor.
        if (!check_layer(device,immediate,surface,&desc,r->reference+i*r->frame_size,
                         r->frame_size,width,height,Sleep,layers,layer)) {
            VALUE("picture readback incomplete or mismatched at",i);
            goto done;
        }
    }
    ok=1;
done:
    while (created) release(views[--created]);
    release(surface);
    release(decoder);
    return ok;
}
