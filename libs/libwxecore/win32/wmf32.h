// SPDX-License-Identifier: MIT
// PE32 classic WMF handles own an immutable copy of the validated record stream.
// Copying to disk uses normal WXE file calls outside the handle lock. Playback
// is separate from storing or duplicating the records.
#pragma once

u32 __stdcall CreateFileW(const u16 *, u32, u32, void *, u32, u32, u32);
int __stdcall WriteFile(u32, const void *, u32, u32 *, void *);
int __stdcall CloseHandle(u32);
u32 __stdcall GetLastError(void);

typedef struct {
    u32 id, size, readers;
    u8 *bits;
} MetaFile;
static MetaFile metafiles[64];
static u32 metafile_serial;

static MetaFile *wmf_lookup(u32 h) {
    MetaFile *m = metafiles + (h & 63);
    return h && m->id == h ? m : NULL;
}
static MetaFile *wmf_acquire(u32 h) {
    enter_dc();
    MetaFile *m = wmf_lookup(h);
    if (m) ++m->readers;
    leave_dc();
    if (!m) SetLastError(6);
    return m;
}
static void wmf_release(MetaFile *m) {
    enter_dc();
    --m->readers;
    leave_dc();
}

static u32 wmf_word(const u8 *p) { return p[0] | (u32)p[1] << 8; }
static u32 wmf_dword(const u8 *p) { return wmf_word(p) | wmf_word(p + 2) << 16; }
static int wmf_valid(const u8 *p, u32 bytes) {
    if (bytes < 24 || (bytes & 1) || wmf_word(p) - 1 > 1 || wmf_word(p + 2) != 9 ||
        (wmf_word(p + 4) != 0x300 && wmf_word(p + 4) != 0x100) || wmf_dword(p + 6) != bytes / 2)
        return 0;
    for (u32 offset = 18; offset <= bytes - 6;) {
        u32 words = wmf_dword(p + offset);
        if (words < 3 || words > (bytes - offset) / 2) return 0;
        if (!wmf_word(p + offset + 4)) return words == 3 && offset == bytes - 6;
        offset += words * 2;
    }
    return 0;
}

u32 WIN(SetMetaFileBitsEx, 8) SetMetaFileBitsEx(u32 size, const void *data) {
    if (!size || !data) { SetLastError(87); return 0; }
    u8 *bits = malloc(size);
    if (!bits) { SetLastError(8); return 0; }
    __builtin_memcpy(bits, data, size);
    if (!wmf_valid(bits, size)) { free(bits); SetLastError(13); return 0; }
    u32 h = 0;
    enter_dc();
    for (u32 i = 0; i < 64; ++i) {
        if (metafiles[i].id) continue;
        h = 0x6b000000 | ((++metafile_serial & 0x3ffff) << 6) | i;
        metafiles[i] = (MetaFile){.id = h, .size = size, .bits = bits};
        break;
    }
    leave_dc();
    if (!h) { free(bits); SetLastError(8); }
    return h;
}

int WIN(DeleteMetaFile, 4) DeleteMetaFile(u32 h) {
    enter_dc();
    MetaFile *m = wmf_lookup(h);
    u8 *bits = m && !m->readers ? m->bits : NULL;
    if (bits) *m = (MetaFile){0};
    leave_dc();
    if (!bits) { SetLastError(m ? 170 : 6); return 0; }
    free(bits);
    return 1;
}

u32 WIN(GetMetaFileBitsEx, 12) GetMetaFileBitsEx(u32 h, u32 size, void *out) {
    MetaFile *m = wmf_acquire(h);
    if (!m) return 0;
    u32 count = m->size;
    if (out) {
        if (count > size) count = size;
        __builtin_memcpy(out, m->bits, count);
    }
    wmf_release(m);
    return count;
}

u32 WIN(CopyMetaFileW, 8) CopyMetaFileW(u32 h, const u16 *name) {
    MetaFile *m = wmf_acquire(h);
    if (!m) return 0;
    u32 copy = SetMetaFileBitsEx(m->size, m->bits);
    if (copy && name) {
        u32 file = CreateFileW(name, 0x40000000, 0, NULL, 2, 0x80, 0);
        u32 error = file == UINT32_MAX ? GetLastError() : 0;
        if (file != UINT32_MAX) {
            for (u32 offset = 0; offset < m->size;) {
                u32 n = 0;
                if (!WriteFile(file, m->bits + offset, m->size - offset, &n, NULL)) {
                    error = GetLastError();
                    if (!error) error = 29;
                    break;
                }
                if (!n || n > m->size - offset) { error = 29; break; }
                offset += n;
            }
            if (!CloseHandle(file) && !error) {
                error = GetLastError();
                if (!error) error = 29;
            }
        }
        if (error || file == UINT32_MAX) {
            DeleteMetaFile(copy);
            copy = 0;
            SetLastError(error ? error : 29);
        }
    }
    wmf_release(m);
    return copy;
}
