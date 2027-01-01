// SPDX-License-Identifier: MIT
#pragma once
#include "windows_video_output.h"

typedef struct { void *data; U row_pitch,depth_pitch; } Mapped;
_Static_assert(sizeof(Mapped)==16, "Win64 D3D11_MAPPED_SUBRESOURCE");

// Both planes use RowPitch. DepthPitch is not a buffer length for a 2D map.
// The reference is tightly packed in the same format as the output texture.
static int match_planes(const Mapped *map,const unsigned char *reference,U row,U rows,U step) {
    if (!map->data || map->row_pitch<row || map->row_pitch%step) return 0;
    for (U y=0;y<rows;y++) {
        const unsigned char *src=(const unsigned char *)map->data+(Q)y*map->row_pitch;
        for (U x=0;x<row;x+=step) {
            if (step==1) {
                if (src[x]!=reference[x]) return 0;
            } else {
                // P010 stores the ten significant bits at the top of each LE word.
                if (src[x+1]!=reference[x+1] || ((src[x]^reference[x])&0xc0)) return 0;
            }
        }
        reference+=row;
    }
    return 1;
}

// One nonblocking check of a completed single-slice output on the immediate
// context. A busy map is inconclusive and must never count as a match.
static int check_readback(Obj *device,Obj *context,Obj *source,const Desc *desc,
                          const unsigned char *reference,Q size) {
    if (!device || !context || !source || !desc || !reference ||
        !desc->width || !desc->height || ((desc->width|desc->height)&1) ||
        desc->width>16384 || desc->height>16384 ||
        (desc->format!=103 && desc->format!=104)) return 0;
    U step=desc->format==104 ? 2 : 1;
    U row=desc->width*step,rows=desc->height+desc->height/2;
    if (size!=(Q)row*rows) return 0;

    Texture staging={desc->width,desc->height,1,1,desc->format,1,0,3,0,0x20000,0};
    Obj *copy=0;
    if (FN(device,5,const Texture *,const void *,Obj **)(device,&staging,0,&copy) || !copy)
        return 0;
    ((void (*)(Obj *,Obj *,Obj *))context->vt[47])(context,copy,source);
    Mapped map={0};
    int match=0;
    if (!FN(context,14,Obj *,U,U,U,Mapped *)(context,copy,0,1,0x100000,&map)) {
        match=match_planes(&map,reference,row,rows,step);
        ((void (*)(Obj *,Obj *,U))context->vt[15])(context,copy,0);
    }
    release(copy);
    return match;
}
