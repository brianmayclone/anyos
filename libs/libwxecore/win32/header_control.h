// SPDX-License-Identifier: MIT
// SysHeader32 for both PE formats: the records and messages a list view needs.
#pragma once
#include <stdint.h>
typedef struct {
    uint32_t mask;
    int width;
    void *text;
    uintptr_t bitmap;
    int capacity, format;
    uintptr_t data;
    int image, order;
    uint32_t type;
    void *filter;
    uint32_t state;
} HeaderItem; // HDITEMW
typedef struct {
    struct { uintptr_t hwnd, id; int code; } header; // NMHDR, padded in PE32+
    int item, button;
    HeaderItem *change;
} HeaderNotice; // NMHEADERW
enum { HDI_WIDTH = 1, HDI_TEXT = 2, HDI_FORMAT = 4, HDI_PARAM = 8, HDI_BITMAP = 16, HDI_IMAGE = 32, HDI_ORDER = 128 };
enum { HDF_RIGHT = 1, HDF_CENTER = 2, HDF_ALIGN = 3, HDF_SORTDOWN = 0x200, HDF_SORTUP = 0x400, HDF_IMAGE = 0x800,
       HDF_IMAGE_RIGHT = 0x1000 };
enum { HDM_GETITEMCOUNT = 0x1200, HDM_DELETEITEM = 0x1202, HDM_LAYOUT = 0x1205, HDM_HITTEST, HDM_GETITEMRECT, HDM_SETIMAGELIST,
       HDM_GETIMAGELIST, HDM_INSERTITEMW, HDM_GETITEMW, HDM_SETITEMW, HDM_ORDERTOINDEX = 0x120f, HDM_GETORDERARRAY = 0x1211,
       HDM_SETORDERARRAY };
// The A codes. The W codes lie 20 below.
enum { HDN_ITEMCHANGING = -300, HDN_ITEMCHANGED = -301, HDN_ITEMCLICK = -302, HDN_ITEMDBLCLICK = -303,
       HDN_DIVIDERDBLCLICK = -305, HDN_BEGINTRACK = -306, HDN_ENDTRACK = -307, HDN_TRACK = -308, HDN_WIDE = 20 };
uintptr_t __stdcall wxe_header_proc(uintptr_t h, uint32_t message, uintptr_t w, uintptr_t l);
