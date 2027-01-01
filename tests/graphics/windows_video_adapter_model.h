// SPDX-License-Identifier: MIT
#pragma once
#include "windows_video_adapter.h"

enum AmCase { AM_UNIQUE, AM_DUP, AM_REMOTE, AM_SOFTWARE, AM_BASIC, AM_DESC,
              AM_ENUM, AM_LIMIT, AM_ABSENT, AM_ZERO };
typedef struct { Obj object; U index,reads,drops; } AmCard;
static Obj am_factory;
static AmCard am_cards[64];
static U am_case,am_calls,am_count,am_bad;
static const Q am_id=0x8123456789abcdefULL;

static U am_drop(Obj *self) {
    AmCard *c=(AmCard *)self;
    if (c->reads!=1 || ++c->drops!=1) am_bad=1;
    return 0;
}

static int am_desc(Obj *self,Adapter *a) {
    AmCard *c=(AmCard *)self;
    U i=c->index;
    if (++c->reads!=1 || c->drops || !a) {
        am_bad=1;
        return -1;
    }
    if (am_case==AM_DESC && i==1) return -1;
    int match=am_case==AM_UNIQUE ? i==1 : am_case==AM_DUP || (i==0 && am_case!=AM_ABSENT);
    a->vendor=match ? 0x10de : 0x8086;
    a->device=match ? 0x1d34 : 0x1234;
    a->luid=am_id+i;
    a->flags=0;
    if (am_case==AM_REMOTE) a->flags=1;
    if (am_case==AM_SOFTWARE) a->flags=2;
    if (am_case==AM_BASIC) { a->vendor=0x1414; a->device=0x8c; }
    if (am_case==AM_ZERO) a->luid=0;
    return 0;
}

static int am_enum(Obj *self,U index,Obj **out) {
    static void *methods[11]={[2]=am_drop,[10]=am_desc};
    if (self!=&am_factory || !out || index!=am_calls++ || index>=64) {
        am_bad=1;
        return -1;
    }
    *out=0;
    if (am_case==AM_ENUM && index==1) return -1;
    if (index==am_count) return (int)0x887a0002;
    AmCard *c=&am_cards[index];
    c->object.vt=methods;
    c->index=index;
    c->reads=c->drops=0;
    *out=&c->object;
    return 0;
}

static int am_select(U test,U count,U calls) {
    am_case=test;
    am_count=count;
    am_calls=am_bad=0;
    Q luid=42;
    U vendor=test==AM_BASIC ? 0x1414 : 0x10de;
    U device=test==AM_BASIC ? 0x8c : 0x1d34;
    Obj *found=select_adapter(&am_factory,vendor,device,&luid);
    if (test==AM_UNIQUE) {
        if (found!=&am_cards[1].object || luid!=am_id+1 || am_cards[1].drops) return 0;
        release(found);
    } else if (found || luid!=42) return 0;
    if (am_bad || am_calls!=calls) return 0;
    for (U i=0;i<count;i++)
        if (am_cards[i].reads!=1 || am_cards[i].drops!=1) return 0;
    return 1;
}

static int adapter_model(void) {
    static void *factory_methods[13]={[12]=am_enum};
    am_factory.vt=factory_methods;
    if (!am_select(AM_UNIQUE,3,4) || !am_select(AM_DUP,2,2) ||
        !am_select(AM_DESC,2,2) || !am_select(AM_ENUM,1,2) ||
        !am_select(AM_LIMIT,64,64) || !am_select(AM_ABSENT,1,2) ||
        !am_select(AM_REMOTE,1,2) || !am_select(AM_SOFTWARE,1,2) ||
        !am_select(AM_BASIC,1,2) || !am_select(AM_ZERO,1,2)) return 0;

    static Adapter a;
    a.vendor=0x10de;
    a.device=0x1d34;
    a.luid=am_id;
    a.flags=0;
    if (!same_adapter(&a,a.vendor,a.device,am_id) ||
        same_adapter(&a,a.vendor,a.device,am_id^(1ULL<<32)) ||
        same_adapter(&a,0x8086,a.device,am_id) ||
        same_adapter(&a,a.vendor,0x1d35,am_id)) return 0;
    for (a.flags=1;a.flags<=2;a.flags++)
        if (same_adapter(&a,a.vendor,a.device,am_id)) return 0;
    a.flags=0;
    a.luid=0;
    if (same_adapter(&a,a.vendor,a.device,0)) return 0;
    a.vendor=0x1414;
    a.device=0x8c;
    a.luid=am_id;
    return !same_adapter(&a,a.vendor,a.device,am_id);
}
