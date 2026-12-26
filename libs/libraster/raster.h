// Turns outlines made of lines into rows of coverage. Needs only the C library.
#pragma once
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

typedef struct { double x, y; } RasterPoint;
typedef struct { int32_t x0, y0, x1, y1; } RasterBox;
// Closed outlines: the points of outline i go from starts[i] to starts[i + 1].
// `even_odd`: a point is inside if an odd number of outlines is around it.
// `smooth`: with the share of each pixel that is covered, else yes or no.
typedef struct { const RasterPoint *points; const size_t *starts; size_t parts; bool even_odd, smooth; RasterBox clip; } RasterShape;
// Pixels from x0 to x1 of row y. Their coverage from 0 to 255 follows, one byte
// each, filled up to a multiple of 8 bytes. If `whole` is set, nothing follows:
// all are 255.
typedef struct { int32_t y, x0, x1, whole; } RasterRow;
typedef struct Raster Raster;

#ifndef RASTER_NAME
#define RASTER_NAME(name) raster_##name
#endif
// NULL if nothing of the shape is inside `clip`, or if there is no memory. The
// shape is not needed afterwards.
Raster *RASTER_NAME(begin)(const RasterShape *shape);
// Bytes that hold at least one row.
size_t RASTER_NAME(room)(const Raster *r);
// Writes as many rows as fit, from top to bottom, and returns their size in bytes. 0: that was all.
size_t RASTER_NAME(rows)(Raster *r, void *out, size_t room);
void RASTER_NAME(end)(Raster *r);
