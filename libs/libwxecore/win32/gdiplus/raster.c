// SPDX-License-Identifier: MIT
// Scan conversion of flat paths with eight sample lines for each pixel row.
// Along a sample line the coverage is exact.
#include "shapes.h"

typedef struct {
    float x, top, bottom, slope;
    int turn, next;
} Edge;
typedef struct { float x; int turn; } Crossing;

static int row_of(float y, int top) {
    float row = gp_floor(y);
    return row <= (float)top ? 0 : (int)row - top;
}
static int build(const Path *p, Span clip, Edge *edges, int *rows) {
    int count = 0;
    for (int i = 0, first = 0; i < p->count; ++i) {
        if ((p->types[i] & PT_KIND) == PT_START) first = i;
        int last = i + 1 == p->count || (p->types[i + 1] & PT_KIND) == PT_START;
        PointF a = p->points[i], b = p->points[last ? first : i + 1];
        int turn = 1;
        if (a.y > b.y) {
            PointF swap = a;
            a = b, b = swap, turn = -1;
        }
        if (!(a.y < b.y) || !(b.y > (float)clip.t) || !(a.y < (float)clip.b) || !(a.x + b.x < 1e30f && a.x + b.x > -1e30f)) continue;
        int row = row_of(a.y, clip.t);
        if (row >= clip.b - clip.t) continue;
        edges[count] = (Edge){a.x, a.y, b.y, (b.x - a.x) / (b.y - a.y), turn, rows[row]};
        rows[row] = ++count;
    }
    return count;
}
// Adds the part [a, b) of a sample line, in units of 1/256 pixel.
static void cover(int *part, int *whole, int a, int b) {
    int i = a >> 8, k = b >> 8;
    if (i == k) {
        part[i] += b - a;
        return;
    }
    part[i] += 256 - (a & 255);
    part[k] += b & 255;
    ++whole[i + 1];
    --whole[k];
}
static int fixed(float x, int width) {
    if (!(x > 0)) return 0;
    return x >= (float)width ? width << 8 : (int)(x * 256);
}
int gp_raster(const Path *p, Span clip, int smooth, RowFn row, void *context) {
    int width = clip.r - clip.l, height = clip.b - clip.t, samples = smooth ? 8 : 1;
    if (width <= 0 || height <= 0 || p->count < 2) return GP_OK;
    if (width > 32768 || height > 32768) return GP_INVALID;
    size_t n = (size_t)p->count;
    char *memory = malloc(n * (sizeof(Edge) + sizeof(int) + sizeof(Crossing)) + ((size_t)height + 2 * (size_t)width + 6) * sizeof(int) + (size_t)width);
    if (!memory) return GP_NO_MEMORY;
    Edge *edges = (Edge *)memory;
    Crossing *hits = (Crossing *)(edges + n);
    int *active = (int *)(hits + n), *rows = active + n, *part = rows + height, *whole = part + width + 2, live = 0;
    u8 *line = (u8 *)(whole + width + 2);
    for (int i = 0; i < height; ++i) rows[i] = 0;
    for (int i = 0; i < width + 2; ++i) part[i] = whole[i] = 0;
    int status = GP_OK, left = build(p, clip, edges, rows);
    for (int y = 0; y < height && (left || live) && !status; ++y) {
        for (int e = rows[y]; e; e = edges[e - 1].next, --left) active[live++] = e - 1;
        if (!live) continue;
        int low = width, high = 0;
        for (int j = 0; j < samples; ++j) {
            float at = (float)(clip.t + y) + ((float)j + .5f) / (float)samples;
            int count = 0;
            for (int i = 0; i < live; ++i) {
                const Edge *e = edges + active[i];
                if (at < e->top || at >= e->bottom) continue;
                Crossing c = {e->x + (at - e->top) * e->slope - (float)clip.l, e->turn};
                int k = count++;
                for (; k && hits[k - 1].x > c.x; --k) hits[k] = hits[k - 1];
                hits[k] = c;
            }
            for (int i = 0, turns = 0; i + 1 < count; ++i) {
                turns += hits[i].turn;
                if (p->fill == FILL_WINDING ? !turns : i & 1) continue;
                int a = fixed(hits[i].x, width), b = fixed(hits[i + 1].x, width);
                if (!smooth) a = ((a + 127) >> 8) << 8, b = ((b + 127) >> 8) << 8; // pixels with their center inside
                if (a >= b) continue;
                cover(part, whole, a, b);
                if (a >> 8 < low) low = a >> 8;
                if ((b + 255) >> 8 > high) high = (b + 255) >> 8;
            }
        }
        int full = 0;
        for (int x = low; x < high; ++x) {
            full += whole[x];
            int c = ((full * 256 + part[x]) * 255 + samples * 128) / (samples * 256);
            line[x] = (u8)(c > 255 ? 255 : c);
        }
        for (int x = low; x <= high && x < width + 2; ++x) part[x] = whole[x] = 0;
        if (low < high) status = row(context, clip.t + y, clip.l + low, high - low, line + low);
        for (int i = 0; i < live;) {
            if (edges[active[i]].bottom <= (float)(clip.t + y + 1)) active[i] = active[--live];
            else ++i;
        }
    }
    free(memory);
    return status;
}
int gp_path_contains(const Path *p, PointF at) {
    int turns = 0, count = 0;
    for (int i = 0, first = 0; i < p->count; ++i) {
        if ((p->types[i] & PT_KIND) == PT_START) first = i;
        int last = i + 1 == p->count || (p->types[i + 1] & PT_KIND) == PT_START;
        PointF a = p->points[i], b = p->points[last ? first : i + 1];
        if ((a.y > at.y) == (b.y > at.y)) continue;
        if (a.x + ((double)at.y - a.y) * ((double)b.x - a.x) / ((double)b.y - a.y) > at.x) continue;
        turns += a.y < b.y ? 1 : -1;
        ++count;
    }
    return p->fill == FILL_WINDING ? turns != 0 : count & 1;
}
