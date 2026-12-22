// SPDX-License-Identifier: MIT
// PE32 private TrueType registration and selected-face table reads.
#include <stdint.h>
typedef uint32_t U;
typedef uint8_t Byte;
#define API __declspec(dllimport) __stdcall
API __declspec(noreturn) void ExitProcess(U);
API U AddFontMemResourceEx(void *, U, void *, U *);
API int RemoveFontMemResourceEx(U);
API U CreateCompatibleDC(U);
API U CreateFontW(int, int, int, int, int, U, U, U, U, U, U, U, U, const uint16_t *);
API U SelectObject(U, U);
API U GetFontData(U, U, U, void *, U);
API int DeleteObject(U);
API int DeleteDC(U);

extern Byte font_data[];
extern const U font_size;
enum { HEAD = 0x64616568, NAME = 0x656d616e };

static U big32(const Byte *p) {
    return (U)p[0] << 24 | (U)p[1] << 16 | (U)p[2] << 8 | p[3];
}

// GetFontData uses a little-endian tag, while sfnt offsets are big-endian.
static U table(U tag, U *length) {
    if (font_size < 12) ExitProcess(1);
    U count = font_data[4] * 256u + font_data[5];
    if (count > (font_size - 12) / 16) ExitProcess(1);
    for (U i = 0; i < count; ++i) {
        const Byte *entry = font_data + 12 + i * 16;
        if (big32(entry) != __builtin_bswap32(tag)) continue;
        U offset = big32(entry + 8);
        *length = big32(entry + 12);
        if (offset > font_size || !*length || *length > font_size - offset) ExitProcess(1);
        return offset;
    }
    ExitProcess(1);
}

static void compare(U dc, U tag, U start, U length, U code) {
    static Byte buffer[8193];
    if (GetFontData(dc, tag, 0, 0, 0) != length) ExitProcess(code);
    for (U offset = 0; offset < length;) {
        U size = length - offset;
        if (size > sizeof(buffer) - 1) size = sizeof(buffer) - 1;
        buffer[size] = 0xa5;
        if (GetFontData(dc, tag, offset, buffer, size) != size || buffer[size] != 0xa5)
            ExitProcess(code);
        for (U j = 0; j < size; ++j)
            if (buffer[j] != font_data[start + offset + j]) ExitProcess(code);
        offset += size;
    }
}

void mainCRTStartup(void) {
    U head_len, name_len, count = 0;
    U head = table(HEAD, &head_len), name = table(NAME, &name_len);
    if (head_len != 54 || big32(font_data + head + 12) != 0x5f0f3cf5) ExitProcess(1);
    if (AddFontMemResourceEx(font_data, 12, 0, &count)) ExitProcess(2);
    U resource = AddFontMemResourceEx(font_data, font_size, 0, &count);
    if (!resource || count != 1) ExitProcess(3);

    // Change the caller's bytes before selection, then restore for comparison.
    font_data[head + 12] ^= 0xff;
    U dc = CreateCompatibleDC(0);
    U font = CreateFontW(-20, 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 0, 0, L"DejaVu Sans");
    if (!dc || !font) ExitProcess(4);
    U old = SelectObject(dc, font);
    if (!old || old == UINT32_MAX) ExitProcess(5);
    Byte bytes[5] = {0, 0, 0, 0, 0xaa};
    if (GetFontData(dc, HEAD, 12, bytes, 4) != 4 || big32(bytes) != 0x5f0f3cf5 ||
        bytes[4] != 0xaa) ExitProcess(6);
    font_data[head + 12] ^= 0xff;
    compare(dc, HEAD, head, head_len, 7);
    compare(dc, NAME, name, name_len, 8);
    compare(dc, 0, 0, font_size, 9);
    if (GetFontData(dc, HEAD, head_len + 1, bytes, 1) != UINT32_MAX ||
        GetFontData(dc, 0x11223344, 0, 0, 0) != UINT32_MAX ||
        GetFontData(0, HEAD, 0, 0, 0) != UINT32_MAX) ExitProcess(10);
    if (SelectObject(dc, old) != font || !DeleteObject(font) || !DeleteDC(dc)) ExitProcess(11);
    if (!RemoveFontMemResourceEx(resource) || RemoveFontMemResourceEx(resource)) ExitProcess(12);
    ExitProcess(0);
}
