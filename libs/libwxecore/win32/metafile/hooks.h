// SPDX-License-Identifier: MIT
// What gdi.c calls for a device context that records a metafile. Rectangles
// and points are passed as int arrays, because each side has its own types.
#pragma once
#include <stddef.h>
#include <stdint.h>
typedef struct Recorder Recorder;

int wxe_meta_state(Recorder *m, unsigned type, const void *data, unsigned bytes);
// `box` is what the record covers, in logical units.
int wxe_meta_shape(Recorder *m, uintptr_t dc, unsigned type, const int *values, unsigned count, const int *box);
int wxe_meta_polygons(Recorder *m, uintptr_t dc, const int *points, const int *counts, int polygons);
int wxe_meta_polyline(Recorder *m, uintptr_t dc, const int *points, int count);
int wxe_meta_text(Recorder *m, uintptr_t dc, int x, int y, unsigned flags, const int *rect, const uint16_t *text,
                  unsigned count, const int *advances);
int wxe_meta_dib(Recorder *m, uintptr_t dc, const int to[4], const int from[4], const void *bits, const void *header,
                 unsigned usage, unsigned op);
int wxe_meta_blit(Recorder *m, uintptr_t dc, int blend, const int to[4], uintptr_t source, const int from[4], unsigned op);
int wxe_meta_fill(Recorder *m, uintptr_t dc, const int *rect, uintptr_t brush);
int wxe_meta_select(Recorder *m, uintptr_t dc, uintptr_t object);
int wxe_meta_region(Recorder *m, uintptr_t region, int mode);
int wxe_meta_is_file(uintptr_t handle);
void wxe_meta_forget(uintptr_t object); // it is about to be deleted
void wxe_meta_size(const Recorder *m, int size[2]);
void wxe_meta_drop(Recorder *m); // the context goes away without a file

// The other way round: contexts of gdi.c.
uintptr_t wxe_dc_record(uintptr_t reference, Recorder *m);
Recorder *wxe_dc_recorder(uintptr_t dc);
