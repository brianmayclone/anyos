// SPDX-License-Identifier: MIT
// Enhanced metafiles: records as in [MS-EMF], and the object behind a handle.
#pragma once
#include "../calls64.h"
#include "hooks.h"

enum {
    EMR_HEADER = 1, EMR_POLYBEZIER, EMR_POLYGON, EMR_POLYLINE, EMR_POLYBEZIERTO, EMR_POLYLINETO, EMR_POLYPOLYLINE,
    EMR_POLYPOLYGON, EMR_SETWINDOWEXTEX, EMR_SETWINDOWORGEX, EMR_SETVIEWPORTEXTEX, EMR_SETVIEWPORTORGEX,
    EMR_SETBRUSHORGEX, EMR_EOF, EMR_SETPIXELV, EMR_SETMAPPERFLAGS, EMR_SETMAPMODE, EMR_SETBKMODE, EMR_SETPOLYFILLMODE,
    EMR_SETROP2, EMR_SETSTRETCHBLTMODE, EMR_SETTEXTALIGN, EMR_SETCOLORADJUSTMENT, EMR_SETTEXTCOLOR, EMR_SETBKCOLOR,
    EMR_OFFSETCLIPRGN, EMR_MOVETOEX, EMR_SETMETARGN, EMR_EXCLUDECLIPRECT, EMR_INTERSECTCLIPRECT,
    EMR_SCALEVIEWPORTEXTEX, EMR_SCALEWINDOWEXTEX, EMR_SAVEDC, EMR_RESTOREDC, EMR_SETWORLDTRANSFORM,
    EMR_MODIFYWORLDTRANSFORM, EMR_SELECTOBJECT, EMR_CREATEPEN, EMR_CREATEBRUSHINDIRECT, EMR_DELETEOBJECT, EMR_ANGLEARC,
    EMR_ELLIPSE, EMR_RECTANGLE, EMR_ROUNDRECT, EMR_ARC, EMR_CHORD, EMR_PIE,
    EMR_LINETO = 54, EMR_GDICOMMENT = 70, EMR_EXTSELECTCLIPRGN = 75, EMR_BITBLT, EMR_STRETCHBLT,
    EMR_STRETCHDIBITS = 81, EMR_EXTCREATEFONTINDIRECTW, EMR_EXTTEXTOUTA, EMR_EXTTEXTOUTW,
    EMR_POLYBEZIER16, EMR_POLYGON16, EMR_POLYLINE16, EMR_POLYBEZIERTO16, EMR_POLYLINETO16, EMR_POLYPOLYLINE16,
    EMR_POLYPOLYGON16, EMR_CREATEMONOBRUSH = 93, EMR_CREATEDIBPATTERNBRUSHPT, EMR_EXTCREATEPEN,
    EMR_ALPHABLEND = 114, EMR_LAST = 122
};
typedef struct { u32 type, bytes; u32 data[]; } Record;
typedef struct { int width, height; } Size;
typedef struct {
    u32 type, bytes;
    Rect bounds, frame; // pixels of the reference device, 0.01 mm; right and bottom included
    u32 signature, version, total, records;
    u16 handles, reserved;
    u32 title, title_at, palette;
    Size device, millimeters;
    u32 pixel_format, pixel_format_at, opengl;
    Size micrometers;
} Header;
_Static_assert(sizeof(Header) == 108, "ENHMETAHEADER");
enum { EMF_SIGNATURE = 0x464d4520, STOCK_OBJECT = 0x80000000u };

struct Recorder {
    u8 *data;
    u32 used, room, records;
    Handle *objects; // by the number in the file, 0 is the file itself
    u32 object_count, object_room;
    Rect bounds, frame; // bounds with right and bottom excluded
    int drawn, framed, failed;
    Size device, millimeters;
    u16 *file;
    Recorder *next;
};

void *meta_add(Recorder *m, u32 type, u32 bytes); // the zeroed data of a new record, or 0
void meta_cover(Recorder *m, Handle dc, const int *box);
const Header *meta_find(Handle file);
Handle meta_keep(u8 *data); // takes over a complete file

// GDI
int GetDeviceCaps(Handle, int);
int GetObjectW(Handle, int, void *);
int LPtoDP(Handle, Point *, int);
int DeleteDC(Handle);
Handle SelectObject(Handle, Handle);
Handle GetCurrentObject(Handle, u32);
Handle GetStockObject(int);
Handle CreateCompatibleDC(Handle);
int GetCurrentPositionEx(Handle, Point *);
