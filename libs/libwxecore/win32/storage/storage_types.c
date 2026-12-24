// SPDX-License-Identifier: MIT
// What a storage says about its object: the streams "\1CompObj" with the name
// of the type and the clipboard format, and "\1Ole" ([MS-OLEDS] 2.3).
#include "storage_com.h"

DISPATCH_IMPORT int __stdcall MultiByteToWideChar(u32, u32, const char *, int, u16 *, int);
DISPATCH_IMPORT int __stdcall WideCharToMultiByte(u32, u32, const u16 *, int, char *, int, const char *, int *);
DISPATCH_IMPORT u32 __stdcall RegisterClipboardFormatW(const u16 *);
DISPATCH_IMPORT int __stdcall GetClipboardFormatNameW(u32, u16 *, int);
void *__stdcall CoTaskMemAlloc(size_t);
void __stdcall CoTaskMemFree(void *);

enum { UNICODE_PART = 0x71b239f4, TEXT_LIMIT = 0x8000, CONVERT_FLAG = 4 };

static u32 read_exact(ComStream *s, void *out, u32 n) {
    u32 done = 0, hr = s->v->read(s, out, n, &done);
    return hr & 0x80000000u ? hr : done == n ? 0 : STG_E_READ;
}
static u32 put(ComStream *s, const void *in, u32 n) {
    u32 done = 0, hr = s->v->write(s, in, n, &done);
    return hr ? hr : done == n ? 0 : STG_E_WRITE;
}
// Reads a text with its length in front; the caller frees it.
static u32 read_text(ComStream *s, u32 length, int wide, u16 **out) {
    *out = NULL;
    if (length > TEXT_LIMIT) return STG_E_READ;
    if (!length) return 0;
    u32 bytes = wide ? length * 2 : length;
    char *raw = stg_alloc(bytes + 2);
    if (!raw) return STG_E_NOMEM;
    u32 hr = read_exact(s, raw, bytes);
    u16 *text = hr ? NULL : CoTaskMemAlloc(((size_t)length + 1) * sizeof *text);
    if (!hr && !text) hr = STG_E_NOMEM;
    if (!hr) {
        int n = (int)length;
        if (wide) __builtin_memcpy(text, raw, bytes);
        else n = MultiByteToWideChar(0, 0, raw, (int)bytes, text, (int)length);
        text[n] = 0;
        *out = text;
    }
    stg_free(raw);
    return hr;
}
static u32 read_format(ComStream *s, int wide, u32 *format) {
    u32 length = 0, hr = read_exact(s, &length, 4);
    if (hr || !length) return hr;
    if (length == 0xffffffff || length == 0xfffffffe) return read_exact(s, format, 4);
    u16 *name;
    hr = read_text(s, length, wide, &name);
    if (!hr && name) *format = RegisterClipboardFormatW(name);
    CoTaskMemFree(name);
    return hr;
}
u32 WIN(ReadFmtUserTypeStg, 12) ReadFmtUserTypeStg(Storage *storage, u16 *format, u16 **name) {
    if (format) *format = 0;
    if (name) *name = NULL;
    if (!storage) return 0x80070057;
    ComStream *s = NULL;
    u32 hr = storage->v->open_stream(storage, u"\1CompObj", NULL, STGM_EXCLUSIVE, 0, &s);
    if (hr) return hr;
    u8 header[28];
    u32 length = 0, id = 0, mark = 0;
    u16 *text = NULL, *skipped = NULL;
    hr = read_exact(s, header, sizeof header);
    if (!hr) hr = read_exact(s, &length, 4);
    if (!hr) hr = read_text(s, length, 0, &text);
    if (!hr) hr = read_format(s, 0, &id);
    // The second half with Unicode texts is optional.
    if (!hr && !read_exact(s, &length, 4) && !read_text(s, length, 0, &skipped) && !read_exact(s, &mark, 4) &&
        mark == UNICODE_PART && !read_exact(s, &length, 4)) {
        u16 *better = NULL;
        u32 other = 0;
        if (!read_text(s, length, 1, &better) && better) {
            CoTaskMemFree(text);
            text = better;
            if (!read_format(s, 1, &other) && other) id = other;
        }
    }
    s->v->release(s);
    CoTaskMemFree(skipped);
    if (!hr && format) *format = (u16)id;
    if (!hr && name) *name = text;
    else CoTaskMemFree(text);
    return hr;
}
static u32 put_text(ComStream *s, const u16 *text, int wide) {
    u32 length = 0;
    while (text && text[length]) ++length;
    if (text) ++length; // With the zero at the end.
    if (wide || !length) {
        u32 hr = put(s, &length, 4);
        return hr || !length ? hr : put(s, text, length * 2);
    }
    int bytes = WideCharToMultiByte(0, 0, text, (int)length, NULL, 0, NULL, NULL);
    char *raw = stg_alloc((size_t)bytes);
    if (!raw) return STG_E_NOMEM;
    WideCharToMultiByte(0, 0, text, (int)length, raw, bytes, NULL, NULL);
    u32 hr = put(s, &bytes, 4);
    if (!hr) hr = put(s, raw, (u32)bytes);
    stg_free(raw);
    return hr;
}
static u32 put_format(ComStream *s, u32 format, const u16 *name, int wide) {
    if (format && !*name) { // One of the numbers that Windows defines.
        u32 pair[2] = {0xffffffff, format};
        return put(s, pair, 8);
    }
    return put_text(s, format ? name : NULL, wide);
}
u32 WIN(WriteFmtUserTypeStg, 12) WriteFmtUserTypeStg(Storage *storage, u16 format, const u16 *name) {
    if (!storage) return 0x80070057;
    StorageStat stat;
    u16 format_name[256] = {0};
    u32 hr = storage->v->stat(storage, &stat, 1);
    ComStream *s = NULL;
    if (!hr) hr = storage->v->create_stream(storage, u"\1CompObj", STGM_CREATE | STGM_WRITE | STGM_EXCLUSIVE, 0, 0, &s);
    if (hr) return hr;
    if (format >= 0xc000) GetClipboardFormatNameW(format, format_name, 256);
    u32 header[7] = {0xfffe0001, 0x0a03, 0xffffffff}, none = 0, mark = UNICODE_PART;
    __builtin_memcpy(header + 3, stat.clsid, 16);
    hr = put(s, header, sizeof header);
    if (!hr) hr = put_text(s, name, 0);
    if (!hr) hr = put_format(s, format, format_name, 0);
    if (!hr) hr = put(s, &none, 4);
    if (!hr) hr = put(s, &mark, 4);
    if (!hr) hr = put_text(s, name, 1);
    if (!hr) hr = put_format(s, format, format_name, 1);
    if (!hr) hr = put(s, &none, 4);
    s->v->release(s);
    return hr;
}

u32 WIN(GetConvertStg, 4) GetConvertStg(Storage *storage) {
    if (!storage) return 0x80070057;
    ComStream *s = NULL;
    u32 head[2], hr = storage->v->open_stream(storage, u"\1Ole", NULL, STGM_EXCLUSIVE, 0, &s);
    if (hr) return hr;
    hr = read_exact(s, head, sizeof head);
    s->v->release(s);
    return hr ? hr : !(head[1] & CONVERT_FLAG); // S_OK: convert this object
}
u32 WIN(SetConvertStg, 8) SetConvertStg(Storage *storage, int convert) {
    if (!storage) return 0x80070057;
    ComStream *s = NULL;
    u32 head[5] = {0x02000001}, hr;
    hr = storage->v->open_stream(storage, u"\1Ole", NULL, STGM_READWRITE | STGM_EXCLUSIVE, 0, &s);
    if (hr == STG_E_FILENOTFOUND) {
        hr = storage->v->create_stream(storage, u"\1Ole", STGM_READWRITE | STGM_EXCLUSIVE, 0, 0, &s);
        if (!hr) hr = put(s, head, sizeof head);
    } else if (!hr) hr = read_exact(s, head, 8);
    if (!hr) hr = s->v->seek(s, 4, 0, NULL);
    head[1] = convert ? head[1] | CONVERT_FLAG : head[1] & ~(u32)CONVERT_FLAG;
    if (!hr) hr = put(s, head + 1, 4);
    if (s) s->v->release(s);
    return hr;
}
// The storages of OLE 1 objects are not converted.
u32 WIN(OleConvertIStorageToOLESTREAM, 8) OleConvertIStorageToOLESTREAM(void *storage, void *old) {
    return storage && old ? 0x800401c1 : 0x80070057; // CONVERT10_E_OLESTREAM_PUT
}
u32 WIN(OleConvertIStorageToOLESTREAMEx, 28)
OleConvertIStorageToOLESTREAMEx(void *storage, u32 format, int width, int height, u32 size, void *medium, void *old) {
    (void)format; (void)width; (void)height; (void)size; (void)medium;
    return OleConvertIStorageToOLESTREAM(storage, old);
}
u32 WIN(OleConvertOLESTREAMToIStorage, 12) OleConvertOLESTREAMToIStorage(void *old, void *storage, const void *device) {
    (void)device;
    return storage && old ? 0x800401c0 : 0x80070057; // CONVERT10_E_OLESTREAM_GET
}
