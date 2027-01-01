// SPDX-License-Identifier: MIT
#pragma once
#include "windows_video_submit.h"

// Synthetic ID3D11VideoContext. Exercise failures on the second buffer so
// cleanup must distinguish a previously released buffer from a live one.
enum SubmitCase { SM_OK, SM_BUSY, SM_GET, SM_NULL, SM_SHORT, SM_RELEASE, SM_SUBMIT, SM_END, SM_BOTH, SM_CLEANUP, SM_SHORT_FINAL };
static Obj sm_ctx,sm_decoder,sm_view;
static const Payload *sm_input;
static U sm_count,sm_index,sm_case,sm_bad;
static Q sm_trace;
#ifndef SM_CAPACITY
#define SM_CAPACITY 16
#endif
static unsigned char sm_bytes[SM_CAPACITY];

static int sm_short(U index) {
    return ((sm_case==SM_SHORT || sm_case==SM_CLEANUP) && index==1) ||
           (sm_case==SM_SHORT_FINAL && index+1==sm_count);
}

static int sm_begin(Obj *self,Obj *decoder,Obj *view,U key_size,const void *key) {
    sm_trace=sm_trace*10+1;
    if (self!=&sm_ctx || decoder!=&sm_decoder || view!=&sm_view || key_size || key) sm_bad=1;
    return sm_case==SM_BUSY ? (int)0x8876021c : 0; // D3DERR_WASSTILLDRAWING
}

static int sm_get(Obj *self,Obj *decoder,U type,U *size,void **data) {
    sm_trace=sm_trace*10+2;
    if (self!=&sm_ctx || decoder!=&sm_decoder || !size || !data ||
        sm_index>=sm_count || sm_input[sm_index].type!=type || !sm_input[sm_index].data) {
        sm_bad=1;
        return -1;
    }
    if (sm_index==1 && sm_case==SM_GET) return -7;
    const Payload *p=&sm_input[sm_index];
    // Ensure every expected byte, including zero padding, must be written.
    for (U i=0;i<sizeof(sm_bytes);i++)
        sm_bytes[i]=i<p->size ? (unsigned char)~p->data[i] : 0xa5;
    *size=sm_short(sm_index) ? p->size-1 : sizeof(sm_bytes);
    *data=sm_index==1 && sm_case==SM_NULL ? 0 : sm_bytes;
    return 0;
}

static int sm_release(Obj *self,Obj *decoder,U type) {
    sm_trace=sm_trace*10+3;
    if (self!=&sm_ctx || decoder!=&sm_decoder || sm_index>=sm_count ||
        sm_input[sm_index].type!=type) {
        sm_bad=1;
        return -1;
    }
    U index=sm_index++;
    const Payload *p=&sm_input[index];
    int untouched=sm_short(index) || (index==1 && sm_case==SM_NULL);
    for (U i=0;i<sizeof(sm_bytes);i++) {
        unsigned char want=i<p->size ? p->data[i] : 0xa5;
        if (untouched && i<p->size) want=(unsigned char)~want;
        if (sm_bytes[i]!=want) sm_bad=1;
    }
    return index==1 && (sm_case==SM_RELEASE || sm_case==SM_CLEANUP) ? -8 : 0;
}

static int sm_submit(Obj *self,Obj *decoder,U count,const BufferDesc *desc) {
    sm_trace=sm_trace*10+4;
    if (self!=&sm_ctx || decoder!=&sm_decoder || !desc || count!=sm_count || sm_index!=count) {
        sm_bad=1;
        return -1;
    }
    for (U i=0;i<count;i++) {
        const BufferDesc *d=&desc[i];
        if (d->type!=sm_input[i].type || d->size!=sm_input[i].size ||
            d->index || d->offset || d->first || d->count || d->width || d->height ||
            d->stride || d->reserved || d->iv || d->iv_size || d->partial ||
            d->encrypted[0] || d->encrypted[1] || d->encrypted[2]) sm_bad=1;
    }
    return sm_case==SM_SUBMIT || sm_case==SM_BOTH ? -11 : 0;
}

static int sm_end(Obj *self,Obj *decoder) {
    sm_trace=sm_trace*10+5;
    if (self!=&sm_ctx || decoder!=&sm_decoder) sm_bad=1;
    return sm_case==SM_END || sm_case==SM_BOTH || sm_case==SM_CLEANUP ? -10 : 0;
}

static int sm_check(const Payload *input,const Payload *expected,U count,U fault,Q trace_wanted) {
    static void *methods[12]={[7]=sm_get,[8]=sm_release,[9]=sm_begin,[10]=sm_end,[11]=sm_submit};
    sm_ctx.vt=methods;
    sm_input=expected;
    sm_count=count;
    sm_case=fault;
    sm_trace=sm_bad=sm_index=0;
    SubmitResult result=submit_picture(&sm_ctx,&sm_decoder,&sm_view,input,count);
    sm_input=0;
    if (sm_bad || sm_trace!=trace_wanted) return 0;
    // A failed End must not replace the earlier Submit error.
    int release_hr=fault==SM_RELEASE || fault==SM_CLEANUP ? -8 : 0;
    if (result.release_hr!=release_hr) return 0;
    int end_hr=fault==SM_END || fault==SM_BOTH || fault==SM_CLEANUP ? -10 : 0;
    if (result.end_hr!=end_hr) return 0;
    U stage;
    int hr=0;
    switch (fault) {
        case SM_OK: stage=trace_wanted ? SUB_OK : SUB_INVALID; break;
        case SM_BUSY: stage=SUB_BEGIN; hr=(int)0x8876021c; break;
        case SM_GET: stage=SUB_GET; hr=-7; break;
        case SM_NULL: stage=SUB_NULL; break;
        case SM_SHORT: case SM_CLEANUP: case SM_SHORT_FINAL: stage=SUB_SHORT; break;
        case SM_RELEASE: stage=SUB_RELEASE; hr=-8; break;
        case SM_SUBMIT: case SM_BOTH: stage=SUB_SUBMIT; hr=-11; break;
        case SM_END: stage=SUB_END; hr=-10; break;
        default: return 0;
    }
    if (result.stage!=stage || result.hr!=hr) return 0;
    if (stage==SUB_GET || stage==SUB_NULL || stage==SUB_SHORT || stage==SUB_RELEASE) {
        const Payload *p=&expected[fault==SM_SHORT_FINAL ? count-1 : 1];
        U capacity=stage==SUB_GET ? 0 : stage==SUB_SHORT ? p->size-1 : SM_CAPACITY;
        if (result.type!=p->type || result.required!=p->size || result.capacity!=capacity) return 0;
    }
    return 1;
}

static int sm_run(const Payload *input,U count,U fault,Q trace_wanted) {
    return sm_check(input,input,count,fault,trace_wanted);
}

static int submit_model(void) {
    static const unsigned char bytes[]={0x11,0,0x33,0x45,0x56,0x67,0x78,0x89,0x9a};
    static const Payload full[]={{0,bytes,2},{4,bytes+1,3},{5,bytes+2,4},{6,bytes+3,6}};
    static const Payload brief[]={{0,bytes,2},{5,bytes+2,4},{6,bytes+3,6}};
    static const Payload wrong[]={{0,bytes,2},{6,bytes+3,6},{5,bytes+2,4}};
    static const Payload empty[]={{0,bytes,2},{5,bytes+2,0},{6,bytes+3,6}};
    static const Payload missing[]={{0,bytes,2},{5,0,4},{6,bytes+3,6}};
    // Trace digits: Begin, Get, Release, Submit, End are 1 through 5.
    static const Q traces[]={
        [SM_OK]=12323232345ULL, [SM_BUSY]=1, [SM_GET]=12325,
        [SM_NULL]=123235, [SM_SHORT]=123235, [SM_RELEASE]=123235,
        [SM_SUBMIT]=12323232345ULL, [SM_END]=12323232345ULL,
        [SM_BOTH]=12323232345ULL, [SM_CLEANUP]=123235, [SM_SHORT_FINAL]=1232323235
    };
    if (!sm_run(brief,3,SM_OK,123232345) || !sm_run(wrong,3,SM_OK,0)) return 0;
    if (!sm_run(empty,3,SM_OK,0) || !sm_run(missing,3,SM_OK,0)) return 0;
    for (U i=SM_OK;i<=SM_SHORT_FINAL;i++) {
        if (!sm_run(full,4,i,traces[i])) {
            VALUE("submit model case failed",i);
            return 0;
        }
    }
    return 1;
}
