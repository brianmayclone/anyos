// SPDX-License-Identifier: MIT
#pragma once
#include "windows_video_output.h"

// Clear DXVA payloads. The codec adapter owns the data, including any
// bitstream padding already accounted for by the slice control entries.
typedef struct { U type; const unsigned char *data; U size; } Payload;
typedef struct {
    U type,index,offset,size,first,count,width,height,stride,reserved;
    void *iv;
    U iv_size,partial,encrypted[3];
} BufferDesc;
_Static_assert(sizeof(BufferDesc)==72 && __builtin_offsetof(BufferDesc,iv)==40,
               "Win64 D3D11_VIDEO_DECODER_BUFFER_DESC");

static int fill_buffer(Obj *ctx,Obj *decoder,const Payload *input,BufferDesc *desc) {
    U capacity=0;
    void *dst=0;
    if (FN(ctx,7,Obj *,U,U *,void **)(ctx,decoder,input->type,&capacity,&dst)) return 0;
    // Every successful Get requires exactly one Release, even on a bad map.
    int valid=dst && capacity>=input->size;
    if (valid) {
        for (U i=0;i<input->size;i++) ((unsigned char *)dst)[i]=input->data[i];
        *desc=(BufferDesc){.type=input->type,.size=input->size};
    }
    int hr=FN(ctx,8,Obj *,U)(ctx,decoder,input->type);
    return !hr && valid;
}

// Transport only. Successful submission does not establish decoded output.
static int submit_picture(Obj *ctx,Obj *decoder,Obj *view,const Payload *input,U count) {
    if (!ctx || !decoder || !view || !input || (count!=3 && count!=4)) return 0;
    // Picture parameters, optional inverse quantization matrix, slices, bitstream.
    if (input[0].type!=0 || (count==4 && input[1].type!=4) ||
        input[count-2].type!=5 || input[count-1].type!=6) return 0;
    for (U i=0;i<count;i++) if (!input[i].data || !input[i].size) return 0;
    if (FN(ctx,9,Obj *,Obj *,U,const void *)(ctx,decoder,view,0,0)) return 0;

    BufferDesc desc[4];
    U filled=0;
    while (filled<count && fill_buffer(ctx,decoder,&input[filled],&desc[filled])) filled++;
    int submitted=filled==count && !FN(ctx,11,Obj *,U,const BufferDesc *)(ctx,decoder,count,desc);
    // Always close a begun frame, including after failed uploads and submissions.
    int end=FN(ctx,10,Obj *)(ctx,decoder);
    return submitted && !end;
}
