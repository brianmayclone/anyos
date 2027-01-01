// SPDX-License-Identifier: MIT
#pragma once
#include "windows_video_output.h"

enum { MAX_VIDEO_LAYERS=16 };
typedef struct { void *data; U row_pitch,depth_pitch; } Mapped;
_Static_assert(sizeof(Mapped)==16, "Win64 D3D11_MAPPED_SUBRESOURCE");

// Both planes use RowPitch. DepthPitch is not a buffer length for a 2D map.
// The reference is tightly packed in the same format as the output texture.
static int match_planes(const Mapped *map,const unsigned char *reference,U row,U rows,U step,const Desc *desc) {
    if (!map->data || map->row_pitch<desc->width*step || map->row_pitch%step) return 0;
    U visible=rows/3*2;
    for (U y=0;y<rows;y++) {
        U physical=y<visible ? y : desc->height+(y-visible);
        const unsigned char *src=(const unsigned char *)map->data+(Q)physical*map->row_pitch;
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

// Top-left crop. Bound retries on a busy staging texture, never repeat the copy.
static int check_layer(Obj *device,Obj *context,Obj *source,const Desc *desc,
                          const unsigned char *reference,Q size,U width,U height,void (*pause)(U),
                          U layers,U layer) {
    if (!device || !context || !source || !desc || !reference ||
        !width || !height || ((width|height)&1) || width>desc->width || height>desc->height ||
        ((desc->width|desc->height)&1) || layer>=layers || layers>MAX_VIDEO_LAYERS ||
        desc->width>16384 || desc->height>16384 ||
        (desc->format!=103 && desc->format!=104)) return 0;
    U step=desc->format==104 ? 2 : 1;
    U row=width*step,rows=height+height/2;
    if (size!=(Q)row*rows) return 0;

    Texture staging={desc->width,desc->height,1,1,desc->format,1,0,3,0,0x20000,0};
    Obj *copy=0;
    if (FN(device,5,const Texture *,const void *,Obj **)(device,&staging,0,&copy) || !copy)
        return 0;
    if (layers==1) {
        ((void (*)(Obj *,Obj *,Obj *))context->vt[47])(context,copy,source);
    } else {
        // One mip per decoder surface. Copy only the output array slice,
        // keeping the previous reference in its original layer.
        typedef void (*CopyRegion)(Obj *,Obj *,U,U,U,U,Obj *,U,const void *);
        ((CopyRegion)context->vt[46])(context,copy,0,0,0,0,source,layer,0);
    }
    Mapped map={0};
    int match=0;
    if (pause) ((void (*)(Obj *))context->vt[111])(context);
    for (U attempt=0;;attempt++) {
        int hr=FN(context,14,Obj *,U,U,U,Mapped *)(context,copy,0,1,0x100000,&map);
        if ((U)hr==0x887a000a && pause && attempt<200) {
            pause(1);
            continue;
        }
        if (hr) break;
        match=match_planes(&map,reference,row,rows,step,desc);
        ((void (*)(Obj *,Obj *,U))context->vt[15])(context,copy,0);
        break;
    }
    release(copy);
    return match;
}

static int check_cropped(Obj *device,Obj *context,Obj *source,const Desc *desc,
                         const unsigned char *reference,Q size,U width,U height,void (*pause)(U)) {
    return check_layer(device,context,source,desc,reference,size,width,height,pause,1,0);
}

static int check_readback(Obj *device,Obj *context,Obj *source,const Desc *desc,
                          const unsigned char *reference,Q size) {
    return desc && check_cropped(device,context,source,desc,reference,size,desc->width,desc->height,0);
}
