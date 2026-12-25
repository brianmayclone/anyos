// SPDX-License-Identifier: MIT
// Regions as bytes: size, CRC-32 and the region in the form of [MS-EMFPLUS].
#include "emfplus.h"

static u32 crc(const u8 *data, u32 bytes) {
    u32 v = 0xffffffffu;
    for (u32 i = 0; i < bytes; ++i) {
        v ^= data[i];
        for (int k = 0; k < 8; ++k) v = v >> 1 ^ (v & 1 ? 0xedb88320u : 0);
    }
    return ~v;
}
static int store(const Region *r, Blob *b) {
    *b = (Blob){0};
    if (!r) return GP_INVALID;
    blob_u32(b, 0), blob_u32(b, 0);
    gp_store_region(b, r);
    if (!b->failed) {
        ((u32 *)(void *)b->data)[0] = b->used - 8;
        ((u32 *)(void *)b->data)[1] = crc(b->data + 8, b->used - 8);
        return GP_OK;
    }
    if (b->data) free(b->data);
    return GP_NO_MEMORY;
}
int WIN(GdipGetRegionDataSize, 8) GdipGetRegionDataSize(const Region *r, u32 *bytes) {
    Blob b;
    int status = bytes ? store(r, &b) : GP_INVALID;
    if (status) return status;
    *bytes = b.used;
    free(b.data);
    return GP_OK;
}
int WIN(GdipGetRegionData, 16) GdipGetRegionData(const Region *r, u8 *out, u32 room, u32 *bytes) {
    Blob b;
    int status = out ? store(r, &b) : GP_INVALID;
    if (status) return status;
    if (room < b.used) status = 5; // InsufficientBuffer
    else __builtin_memcpy(out, b.data, b.used);
    if (bytes && !status) *bytes = b.used;
    free(b.data);
    return status;
}

typedef struct { const u8 *at; u32 left; } Input;
static int take(Input *in, void *out, u32 bytes) {
    if (in->left < bytes) return 0;
    if (bytes) __builtin_memcpy(out, in->at, bytes);
    in->at += bytes, in->left -= bytes;
    return 1;
}
// Points are floats, or pairs of 16-bit numbers where the flags say so.
static int load_path(Input in, Path *path) {
    u32 head[3];
    if (!take(&in, head, 12) || head[1] > in.left || head[1] > 1u << 24 || head[2] & 0x800) return GP_INVALID;
    gp_path_init(path, head[2] & 0x2000 ? FILL_WINDING : FILL_ALTERNATE);
    u32 count = head[1], small = head[2] >> 14 & 1, bytes = count * (small ? 4 : 8);
    if (!count) return GP_OK;
    if (in.left < bytes || in.left - bytes < count) return GP_INVALID;
    int status = GP_OK;
    for (u32 i = 0; i < count && !status; ++i) {
        short pair[2];
        PointF p;
        if (small) __builtin_memcpy(pair, in.at + 4 * i, 4), p = (PointF){pair[0], pair[1]};
        else __builtin_memcpy(&p, in.at + 8 * i, 8);
        status = gp_path_add(path, p, in.at[bytes + i]);
    }
    return status;
}
static int load_node(Input *in, Region *out, int depth) {
    u32 kind, bytes;
    gp_region_init(out, REGION_INFINITE);
    if (depth > 64 || !take(in, &kind, 4)) return GP_INVALID;
    if (kind == 0x10000003) return GP_OK;
    if (kind == 0x10000002) return out->kind = REGION_EMPTY, GP_OK;
    if (kind == 0x10000000) return out->kind = REGION_RECT, take(in, &out->rect, 16) ? GP_OK : GP_INVALID;
    if (kind == 0x10000001) {
        if (!take(in, &bytes, 4) || bytes > in->left) return GP_INVALID;
        Path path;
        gp_path_init(&path, FILL_ALTERNATE);
        int status = load_path((Input){in->at, bytes}, &path);
        in->at += bytes, in->left -= bytes;
        if (status) gp_path_free(&path);
        else out->kind = REGION_PATH, out->path = path;
        return status;
    }
    if (kind < 1 || kind > 5) return GP_INVALID;
    Region with;
    int status = load_node(in, out, depth + 1);
    if (!status) {
        status = load_node(in, &with, depth + 1);
        if (!status) status = gp_region_combine(out, &with, (int)kind); // takes it over
        else gp_region_free(&with);
    }
    return status;
}
int gp_load_region(const u8 *data, u32 bytes, Region *out) {
    Input in = {data, bytes};
    u32 head[2];
    if (!take(&in, head, 8) || head[0] >> 12 != (u32)PLUS_VERSION >> 12) return GP_INVALID;
    int status = load_node(&in, out, 0);
    if (status) gp_region_free(out);
    return status;
}
int WIN(GdipCreateRegionRgnData, 12) GdipCreateRegionRgnData(const u8 *data, int bytes, Region **out) {
    u32 head[2];
    if (!data || !out || bytes < 16) return GP_INVALID;
    __builtin_memcpy(head, data, 8);
    if (head[0] > (u32)bytes - 8 || head[1] != crc(data + 8, head[0])) return GP_INVALID;
    Region *r = malloc(sizeof *r);
    if (!r) return GP_NO_MEMORY;
    int status = gp_load_region(data + 8, head[0], r);
    if (status) free(r), r = NULL;
    *out = r;
    return status;
}
