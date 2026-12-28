// SPDX-License-Identifier: MIT
// Rasterize the solid path records emitted by gp_meta_fill. Keep all drawing
// private until the whole stream has succeeded, including its end record.
#pragma once
typedef int (__stdcall *PlusVisitor)(int, u32, u32, const u8 *, void *);
int GdipEnumerateMetafileDestRectI(const Graphics *, const Bitmap *, const int *, PlusVisitor, void *, const ImageAttributes *);
int GdipCreatePath2(const PointF *, const u8 *, int, int, Path **);
int GdipDeletePath(Path *);
int GdipCreateSolidFill(u32, Brush **);
int GdipDeleteBrush(Brush *);
int GdipGraphicsClear(Graphics *, u32);

typedef struct {
    Graphics *graphics;
    Path *paths[PLUS_OBJECTS];
    int status, started, ended;
} PlusPlayback;

static int plus_record(PlusPlayback *p, int type, u32 flags, u32 bytes, const u8 *data) {
    if (type == 1 || type == 14) return GP_OK; // outer EMF header and EOF
    if (p->ended) return GP_INVALID;
    if (type == PLUS_HEADER) {
        if (p->started || bytes != 16) return GP_INVALID;
        p->started = 1;
        return GP_OK;
    }
    if (!p->started) return GP_INVALID;
    if (type == PLUS_END) {
        p->ended = 1;
        return bytes ? GP_INVALID : GP_OK;
    }
    if (type == PLUS_COMMENT) return GP_OK;
    u32 id = flags & 255;
    if (type == PLUS_OBJECT) {
        if (flags >> 8 != OBJECT_PATH) return GP_UNSUPPORTED;
        if (id >= PLUS_OBJECTS || bytes < 12) return GP_INVALID;
        u32 head[3];
        __builtin_memcpy(head, data, 12);
        if (head[0] != PLUS_VERSION || (head[2] & ~0x2000u)) return GP_UNSUPPORTED;
        u32 n = head[1];
        if (!n || n > (bytes - 12) / 9 || n > (1u << 20)) return GP_INVALID;
        const PointF *points = (const PointF *)(data + 12);
        for (u32 i = 0; i < n; ++i)
            if (!(points[i].x >= -1e7f && points[i].x <= 1e7f &&
                  points[i].y >= -1e7f && points[i].y <= 1e7f)) return GP_INVALID;
        if (p->paths[id]) GdipDeletePath(p->paths[id]);
        p->paths[id] = NULL;
        return GdipCreatePath2(points, data + 12 + 8 * n, (int)n,
                               head[2] ? FILL_WINDING : FILL_ALTERNATE, &p->paths[id]);
    }
    if (type != PLUS_CLEAR && type != PLUS_FILL_PATH) return GP_UNSUPPORTED;
    if (bytes != 4) return GP_INVALID;
    u32 color;
    __builtin_memcpy(&color, data, 4);
    if (type == PLUS_CLEAR) return GdipGraphicsClear(p->graphics, color);
    if ((flags & ~255u) != PLUS_SOLID) return GP_UNSUPPORTED;
    if (id >= PLUS_OBJECTS || !p->paths[id]) return GP_INVALID;
    Brush *brush = NULL;
    int status = GdipCreateSolidFill(color, &brush);
    if (status) return status;
    status = gp_fill_path(p->graphics, p->paths[id], brush);
    GdipDeleteBrush(brush);
    return status;
}

static int __stdcall plus_visit(int type, u32 flags, u32 bytes, const u8 *data, void *ctx) {
    PlusPlayback *p = ctx;
    p->status = plus_record(p, type, flags, bytes, data);
    return !p->status;
}

static int plus_frame(const Bitmap *b, Bitmap **frame) {
    if (!b->meta->file || b->width <= 0 || b->height <= 0) return GP_INVALID;
    if ((size_t)b->width * b->height > (1u << 24)) return GP_NO_MEMORY;
    int status = GdipCreateBitmapFromScan0(b->width, b->height, 0, 0x26200a, NULL, frame);
    if (status) return status;
    PlusPlayback p = {0};
    status = GdipGetImageGraphicsContext(*frame, &p.graphics);
    if (!status) {
        int box[4] = {0, 0, b->width, b->height};
        status = GdipEnumerateMetafileDestRectI(p.graphics, b, box, plus_visit, &p, NULL);
        if (p.status) status = p.status;
        if (!status && !p.ended) status = GP_INVALID;
        for (int i = 0; i < PLUS_OBJECTS; ++i)
            if (p.paths[i]) GdipDeletePath(p.paths[i]);
        GdipDeleteGraphics(p.graphics);
    }
    if (status) GdipDisposeImage(*frame);
    return status;
}
