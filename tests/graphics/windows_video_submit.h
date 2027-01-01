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

// Keep the first failure even when closing the frame also fails.
// HRESULTs are zero for local validation failures.
enum SubmitStage {
    SUB_OK, SUB_INVALID, SUB_BEGIN, SUB_GET, SUB_NULL, SUB_SHORT,
    SUB_RELEASE, SUB_SUBMIT, SUB_END
};
typedef struct {
    U stage;
    int hr;
    U type,required,capacity;
    int release_hr,end_hr;
} SubmitResult;

static SubmitResult fill_buffer(Obj *ctx,Obj *decoder,const Payload *input,BufferDesc *desc) {
    SubmitResult result={.type=input->type,.required=input->size};
    void *dst=0;
    result.hr=FN(ctx,7,Obj *,U,U *,void **)(ctx,decoder,input->type,&result.capacity,&dst);
    if (result.hr) {
        result.stage=SUB_GET;
        return result;
    }
    // Every successful Get requires exactly one Release, even on a bad map.
    if (!dst) result.stage=SUB_NULL;
    else if (result.capacity<input->size) result.stage=SUB_SHORT;
    else {
        for (U i=0;i<input->size;i++) ((unsigned char *)dst)[i]=input->data[i];
        *desc=(BufferDesc){.type=input->type,.size=input->size};
    }
    int hr=FN(ctx,8,Obj *,U)(ctx,decoder,input->type);
    result.release_hr=hr;
    if (hr && result.stage==SUB_OK) {
        result.hr=hr;
        result.stage=SUB_RELEASE;
    }
    return result;
}

// Transport only. Successful submission does not establish decoded output.
static SubmitResult submit_picture(Obj *ctx,Obj *decoder,Obj *view,const Payload *input,U count) {
    SubmitResult result={.stage=SUB_INVALID};
    if (!ctx || !decoder || !view || !input || (count!=3 && count!=4)) return result;
    // Picture parameters, optional inverse quantization matrix, slices, bitstream.
    if (input[0].type!=0 || (count==4 && input[1].type!=4) ||
        input[count-2].type!=5 || input[count-1].type!=6) return result;
    for (U i=0;i<count;i++) if (!input[i].data || !input[i].size) return result;
    int hr=FN(ctx,9,Obj *,Obj *,U,const void *)(ctx,decoder,view,0,0);
    if (hr) return (SubmitResult){.stage=SUB_BEGIN,.hr=hr};

    BufferDesc desc[4];
    for (U i=0;i<count;i++) {
        result=fill_buffer(ctx,decoder,&input[i],&desc[i]);
        if (result.stage!=SUB_OK) break;
    }
    if (result.stage==SUB_OK) {
        hr=FN(ctx,11,Obj *,U,const BufferDesc *)(ctx,decoder,count,desc);
        result=(SubmitResult){.stage=hr ? SUB_SUBMIT : SUB_OK,.hr=hr};
    }
    // Always close a begun frame, including after failed uploads and submissions.
    result.end_hr=FN(ctx,10,Obj *)(ctx,decoder);
    if (result.end_hr && result.stage==SUB_OK) {
        result.stage=SUB_END;
        result.hr=result.end_hr;
    }
    return result;
}
