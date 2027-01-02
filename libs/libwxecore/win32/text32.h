// SPDX-License-Identifier: MIT
// PE32 text placement and glyph masks. The system font maps every code
// unit to itself, so glyph indices and characters are interchangeable.
typedef struct {
    u32 width, height;
    int x, y;
    short dx, dy;
} GlyphMetrics;

static u32 glyph_outline(u32 dc, u32 ch, u32 flags, GlyphMetrics *metrics_out, u32 capacity,
                         u8 *data, const int *matrix, int *empty) {
    u32 format = flags & ~0x180u; // GGO_GLYPH_INDEX, GGO_UNHINTED
    TextMetrics tm;
    if (!metrics_out || ch > 0xffff || (format > 1 && (format < 4 || format > 6)) ||
        (matrix && (matrix[0] != 65536 || matrix[1] || matrix[2] || matrix[3] != 65536))) {
        SetLastError(87);
        return UINT32_MAX;
    }
    if (!metrics(dc, &tm)) return UINT32_MAX;
    u16 text = (u16)ch;
    int advance[2];
    u32 surface = wxe_call(0x118, 0, 0, 0, 0);
    if (!surface || surface == UINT32_MAX || !GetTextExtentPoint32W(dc, &text, 1, advance)) return UINT32_MAX;
    // Centering in a padded cell preserves a negative left bearing.
    int side = 2 * tm.height + 8;
    u8 *mask = malloc(side * side);
    if (!mask) {
        SetLastError(8);
        return UINT32_MAX;
    }
    __builtin_memset(mask, 0, side * side);
    TextRequest r = {.flags = 0x821 | face_flag(context(dc)), .size = tm.height - tm.internal, .width = side, .height = side};
    u32 result = UINT32_MAX;
    for (int top = 0; top < side; top += r.rows) {
        r.top = top;
        r.rows = min_i(side - top, 65536 / side);
        r.mask = (uintptr_t)(mask + top * side);
        if (!request_text(surface, &text, 1, &r)) goto done;
    }
    int left = (side - (int)r.measured) / 2, base = (r.flags & TEXT_FIXED) ? r.extent * 4 / 5 : tm.ascent;
    int x0 = side, y0 = side, x1 = 0, y1 = 0;
    for (int y = 0; y < side; ++y)
        for (int x = 0; x < side; ++x) {
            if (mask[y * side + x] <= 1) continue;
            x0 = min_i(x0, x);
            y0 = min_i(y0, y);
            x1 = max_i(x1, x + 1);
            y1 = max_i(y1, y + 1);
        }
    int blank = !x1;
    if (empty) *empty = blank;
    // An empty glyph still has a one pixel black box.
    if (blank) x0 = left, y0 = base, x1 = x0 + 1, y1 = y0 + 1;
    *metrics_out = (GlyphMetrics){x1 - x0, y1 - y0, x0 - left, base - y0, (short)advance[0], 0};
    result = 0;
    if (!format || blank) goto done;
    u32 stride = ((format == 1 ? (u32)(x1 - x0 + 7) / 8 : (u32)(x1 - x0)) + 3) & ~3u;
    result = stride * (y1 - y0);
    if (!data) goto done;
    if (capacity < result) {
        SetLastError(122);
        result = UINT32_MAX;
        goto done;
    }
    __builtin_memset(data, 0, result);
    u32 levels = format == 1 ? 0 : 1u << (2 * (format - 3));
    for (int y = y0; y < y1; ++y) {
        u8 *line = data + stride * (y - y0);
        for (int x = x0; x < x1; ++x) {
            u32 a = mask[y * side + x];
            if (a <= 1) continue;
            if (levels) line[x - x0] = (u8)((a * levels + 127) / 255);
            else if (a >= 128) line[(x - x0) / 8] |= 0x80 >> ((x - x0) % 8);
        }
    }
done:
    free(mask);
    return result;
}
u32 WIN(GetGlyphOutlineW, 28) GetGlyphOutlineW(u32 dc, u32 ch, u32 flags, GlyphMetrics *metrics_out, u32 capacity,
                                              u8 *data, const int *matrix) {
    return glyph_outline(dc, ch, flags, metrics_out, capacity, data, matrix, NULL);
}
u32 WIN(GetGlyphOutlineA, 28) GetGlyphOutlineA(u32 dc, u32 ch, u32 flags, GlyphMetrics *out, u32 capacity, u8 *data,
                                              const int *matrix) {
    if (!(flags & 0x80) && ch > 127) {
        char bytes[4];
        int n = 0;
        for (int shift = 24; shift >= 0; shift -= 8)
            if (n || (ch >> shift) & 255) bytes[n++] = (char)(ch >> shift);
        u16 wide[2];
        ch = MultiByteToWideChar(0, 0, bytes, n, wide, 2) == 1 ? wide[0] : '?';
    }
    return GetGlyphOutlineW(dc, ch, flags, out, capacity, data, matrix);
}

// The same mask supplies both the integer and floating-point bearings.
// Its origin is relative to the pen, so the right bearing can be negative.
typedef struct { int left; u32 ink; int right; } CharABC;
typedef struct { float left, ink, right; } CharABCFloat;

static int character_bounds(u32 dc, u32 first, u32 last, int ansi, CharABC *abc, CharABCFloat *floats) {
    if ((!abc && !floats) || first > last || last > (ansi ? 255u : 65535u)) {
        SetLastError(87);
        return 0;
    }
    for (u32 c = first; c <= last; ++c) {
        GlyphMetrics m;
        u16 ch = (u16)c;
        if (ansi && c > 127) {
            char byte = (char)c;
            if (MultiByteToWideChar(0, 0, &byte, 1, &ch, 1) != 1) ch = '?';
        }
        int empty;
        if (glyph_outline(dc, ch, 0, &m, 0, NULL, NULL, &empty) == UINT32_MAX) return 0;
        // The placeholder box returned for a blank outline contains no ink.
        if (empty) m.width = 0;
        int right = m.dx - m.x - (int)m.width;
        if (abc) abc[c - first] = (CharABC){m.x, m.width, right};
        else floats[c - first] = (CharABCFloat){(float)m.x, (float)m.width, (float)right};
    }
    return 1;
}

int WIN(GetCharABCWidthsW, 16) GetCharABCWidthsW(u32 dc, u32 first, u32 last, CharABC *out) {
    return character_bounds(dc, first, last, 0, out, NULL);
}
int WIN(GetCharABCWidthsA, 16) GetCharABCWidthsA(u32 dc, u32 first, u32 last, CharABC *out) {
    return character_bounds(dc, first, last, 1, out, NULL);
}
int WIN(GetCharABCWidthsFloatW, 16) GetCharABCWidthsFloatW(u32 dc, u32 first, u32 last, CharABCFloat *out) {
    return character_bounds(dc, first, last, 0, NULL, out);
}
int WIN(GetCharABCWidthsFloatA, 16) GetCharABCWidthsFloatA(u32 dc, u32 first, u32 last, CharABCFloat *out) {
    return character_bounds(dc, first, last, 1, NULL, out);
}

int WIN(GetCharWidthI, 20) GetCharWidthI(u32 dc, u32 first, u32 count, const u16 *glyphs, int *out) {
    if (!out || count > 65536 || (!glyphs && first > 65536 - count)) {
        SetLastError(87);
        return 0;
    }
    for (u32 i = 0; i < count; ++i) {
        u16 ch = glyphs ? glyphs[i] : (u16)(first + i);
        int size[2];
        if (!GetTextExtentPoint32W(dc, &ch, 1, size)) return 0;
        out[i] = size[0];
    }
    return 1;
}

// Blocks the system font draws: Latin, punctuation and currency signs.
u32 WIN(GetFontUnicodeRanges, 8) GetFontUnicodeRanges(u32 dc, void *out) {
    static const u16 ranges[][2] = {{0x20, 95}, {0xa0, 0xe0}, {0x2010, 24}, {0x20ac, 1}, {0x2122, 1}};
    enum { COUNT = sizeof ranges / sizeof *ranges, BYTES = 16 + sizeof ranges };
    if (!context(dc)) return 0;
    if (out) {
        u32 *head = out, glyphs = 0;
        for (u32 i = 0; i < COUNT; ++i) glyphs += ranges[i][1];
        head[0] = BYTES;
        head[1] = 0;
        head[2] = glyphs;
        head[3] = COUNT;
        __builtin_memcpy(head + 4, ranges, sizeof ranges);
    }
    return BYTES;
}
u32 WIN(GetGlyphIndicesW, 20) GetGlyphIndicesW(u32 dc, const u16 *s, int n, u16 *out, u32 flags) {
    (void)flags;
    if (!context(dc) || !s || !out || n < 0) return UINT32_MAX;
    for (int i = 0; i < n; ++i) out[i] = s[i];
    return n;
}
u32 WIN(GetFontLanguageInfo, 4) GetFontLanguageInfo(u32 dc) { return context(dc) ? 0 : 0x80000000; }
// The font service exposes no outline tables.
u32 WIN(GetOutlineTextMetricsA, 12) GetOutlineTextMetricsA(u32 dc, u32 bytes, void *out) {
    return (void)bytes, (void)out, context(dc), 0;
}
u32 WIN(GetOutlineTextMetricsW, 12) GetOutlineTextMetricsW(u32 dc, u32 bytes, void *out) {
    return GetOutlineTextMetricsA(dc, bytes, out);
}
// Every logical font maps to the one family of the font service.
int WIN(GetTextFaceW, 12) GetTextFaceW(u32 dc, int count, u16 *out) {
    static const u16 family[] = L"Inter";
    const int all = sizeof family / sizeof *family;
    if (!context(dc) || (out && count <= 0)) {
        SetLastError(87);
        return 0;
    }
    if (!out) return all;
    const int n = count < all ? count : all;
    for (int i = 0; i < n; ++i) out[i] = i == n - 1 ? 0 : family[i];
    return n;
}
int WIN(GetTextFaceA, 12) GetTextFaceA(u32 dc, int count, char *out) {
    u16 wide[32];
    const int n = GetTextFaceW(dc, out && count < 32 ? count : 32, out ? wide : NULL);
    for (int i = 0; out && i < n; ++i) out[i] = (char)wide[i];
    return n ? n - 1 : 0;
}
int WIN(GetTextExtentPointW, 16) GetTextExtentPointW(u32 dc, const u16 *s, int n, int *out) {
    return GetTextExtentPoint32W(dc, s, n, out);
}

int WIN(GetTextExtentPointA, 16) GetTextExtentPointA(u32 dc, const char *s, int n, int *out) {
    return GetTextExtentPoint32A(dc, s, n, out);
}

int WIN(MoveToEx, 16) MoveToEx(u32 dc, int x, int y, Point *old) {
    Context *d = context(dc);
    if (!d) return 0;
    if (old) *old = d->position;
    d->position = (Point){x, y};
    return 1;
}
u32 WIN(SetTextAlign, 8) SetTextAlign(u32 dc, u32 align) {
    Context *d = context(dc);
    if (!d || align & ~0x11fu) return UINT32_MAX;
    u32 old = d->align;
    d->align = align;
    return old;
}
u32 WIN(GetTextAlign, 4) GetTextAlign(u32 dc) {
    Context *d = context(dc);
    return d ? d->align : UINT32_MAX;
}

static int text_at(Context *d, const TextMetrics *tm, int x, int y, const u16 *s, int n, int opaque, Rect clip) {
    int width, height;
    u32 *pixels = wxe_dc_pixels(d->handle, &width, &height);
    if (!pixels) return 0;
    Rect line = {x, y, x, y};
    clip = overlap(clip, dc_bounds(d, width, height));
    int ok = draw_wide(d->surface, s, n, &line, 0x920 | face_flag(d), tm->height - tm->internal, pixels, width, height, width,
                       opaque_color(d, d->text), opaque_color(d, d->background), opaque, clip);
    wxe_dc_dirty(d->handle);
    return ok;
}
int WIN(ExtTextOutW, 32) ExtTextOutW(u32 dc, int x, int y, u32 options, const Rect *rect, const u16 *s, u32 n,
                                    const int *dx) {
    enum { OPAQUE = 2, CLIPPED = 4 };
    Context *d = context(dc);
    TextMetrics tm;
    if (!d || !metrics(dc, &tm)) return 0;
    if ((n && !s) || n > 4096 || ((options & (OPAQUE | CLIPPED)) && !rect)) {
        SetLastError(87);
        return 0;
    }
    if (d->align & 1) x = d->position.x, y = d->position.y; // TA_UPDATECP
    int extent[2] = {0, tm.height};
    if (dx) {
        for (u32 i = 0; i < n; ++i) extent[0] += dx[i];
    } else if (n && (d->align & 7) && !GetTextExtentPoint32W(dc, s, n, extent)) {
        return 0;
    }
    if (d->align & 1) d->position.x += (d->align & 6) == 2 ? -extent[0] : (d->align & 6) == 6 ? 0 : extent[0];
    if ((d->align & 6) == 2) x -= extent[0];
    else if ((d->align & 6) == 6) x -= extent[0] / 2;
    if ((d->align & 24) == 24) y -= tm.ascent;
    else if (d->align & 8) y -= tm.height;
    if (!device_point(d, &x, &y)) return 0;
    Rect clip = {-65536, -65536, 65536, 65536};
    if (rect && options & (OPAQUE | CLIPPED)) {
        Rect area = *rect;
        if (!device_point(d, &area.left, &area.top) || !device_point(d, &area.right, &area.bottom)) return 0;
        if (options & OPAQUE) {
            int w, h;
            u32 *pixels = wxe_dc_pixels(dc, &w, &h);
            if (!pixels) return 0;
            Image im = {pixels, w, h, 0};
            Rect r = overlap(area, dc_bounds(d, w, h));
            if (r.left < r.right && r.top < r.bottom)
                fill(&im, r.left, r.top, r.right, r.bottom, opaque_color(d, d->background));
            wxe_dc_dirty(dc); // The text below reads the pixels again.
        }
        if (options & CLIPPED) clip = area;
    }
    int opaque = d->opaque == 2 && !(options & OPAQUE);
    int ok = 1;
    if (!dx) {
        if (n) ok = text_at(d, &tm, x, y, s, n, opaque, clip) || s[0] <= ' ';
    } else {
        for (u32 i = 0; i < n; x += dx[i++])
            if (s[i] > ' ') text_at(d, &tm, x, y, s + i, 1, opaque, clip);
    }
    wxe_dc_dirty(dc);
    return ok;
}
int WIN(ExtTextOutA, 32) ExtTextOutA(u32 dc, int x, int y, u32 options, const Rect *rect, const char *s, u32 n,
                                    const int *dx) {
    if (!n) return ExtTextOutW(dc, x, y, options, rect, NULL, 0, NULL);
    if (!s || n > 4096) {
        SetLastError(87);
        return 0;
    }
    if (options & 16) return ExtTextOutW(dc, x, y, options, rect, (const u16 *)s, n, dx); // ETO_GLYPH_INDEX
    u16 *wide = malloc(n * sizeof(u16));
    if (!wide) {
        SetLastError(8);
        return 0;
    }
    int units = MultiByteToWideChar(0, 0, s, n, wide, n);
    // Per-character distances only apply when no sequence was joined.
    int ok = units > 0 && ExtTextOutW(dc, x, y, options, rect, wide, units, units == (int)n ? dx : NULL);
    free(wide);
    return ok;
}

typedef struct {
    u32 bytes;
    void *text;
    u32 *order;
    int *dx, *caret;
    u8 *classes;
    u16 *glyphs;
    u32 count;
    int fit;
} Placement;
u32 WIN(GetCharacterPlacementW, 24) GetCharacterPlacementW(u32 dc, const u16 *s, int n, int most, Placement *p, u32 flags) {
    TextMetrics tm;
    if (!s || n < 0 || !p || p->bytes < sizeof *p || !metrics(dc, &tm)) return 0;
    int count = min_i(n, (int)p->count), x = 0, i = 0;
    for (; i < count; ++i) {
        int extent[2];
        if (!GetTextExtentPoint32W(dc, s + i, 1, extent)) return 0;
        if (flags & 0x100000 && x + extent[0] > most) break; // GCP_MAXEXTENT
        if (p->text) ((u16 *)p->text)[i] = s[i];
        if (p->order) p->order[i] = i;
        if (p->dx) p->dx[i] = extent[0];
        if (p->caret) p->caret[i] = x;
        if (p->classes) p->classes[i] = 1; // GCPCLASS_LATIN
        if (p->glyphs) p->glyphs[i] = s[i];
        x += extent[0];
    }
    p->count = p->fit = i;
    return (u32)tm.height << 16 | (x & 0xffff);
}
u32 WIN(GetCharacterPlacementA, 24) GetCharacterPlacementA(u32 dc, const char *s, int n, int most, Placement *p, u32 flags) {
    if (!s || n <= 0 || n > 4096 || !p) return 0;
    u16 *wide = malloc(n * sizeof(u16));
    if (!wide) return 0;
    int units = MultiByteToWideChar(0, 0, s, n, wide, n);
    char *text = p->text;
    p->text = NULL;
    u32 result = units > 0 ? GetCharacterPlacementW(dc, wide, units, most, p, flags) : 0;
    p->text = text;
    if (result && text) WideCharToMultiByte(0, 0, wide, p->fit, text, n, NULL, NULL);
    free(wide);
    return result;
}

u32 WIN(SetPixel, 16) SetPixel(u32 dc, int x, int y, u32 color) {
    Context *d = context(dc);
    int w, h;
    u32 *pixels = d && device_point(d, &x, &y) ? wxe_dc_pixels(dc, &w, &h) : NULL;
    if (!pixels) return UINT32_MAX;
    if (!clip_contains(dc_bounds(d, w, h), &d->hole, x, y)) return UINT32_MAX;
    if (d->painting && d->paint_count &&
        !point_in_parts(paint_parts[d - contexts], d->paint_count, x, y)) return UINT32_MAX;
    pixels[y * w + x] = opaque_color(d, color);
    wxe_dc_dirty(dc);
    return color & 0xffffff;
}
int WIN(SetPixelV, 16) SetPixelV(u32 dc, int x, int y, u32 color) { return SetPixel(dc, x, y, color) != UINT32_MAX; }

const u32 *wxe_pixels_of(u32 bitmap, int *w, int *h);
int wxe_has_alpha(u32 bitmap);
int WIN(GetDIBits, 28) GetDIBits(u32 dc, u32 bitmap, u32 start, u32 lines, u8 *bits, u8 *info, u32 usage) {
    int w, h;
    const u32 *pixels = context(dc) ? wxe_pixels_of(bitmap, &w, &h) : NULL;
    u32 *head = (u32 *)info;
    if (!pixels || !info || usage || head[0] < 40) {
        SetLastError(87);
        return 0;
    }
    u32 depth = head[3] >> 16;
    if (!bits && !depth) { // Describe the bitmap only.
        head[1] = w;
        head[2] = h;
        head[3] = 1 | 32 << 16;
        head[4] = 0;
        head[5] = w * h * 4;
        return 1;
    }
    if ((depth != 24 && depth != 32) || head[4]) {
        SetLastError(50);
        return 0;
    }
    int down = (int)head[2] < 0;
    u32 columns = head[1], rows = down ? 0u - head[2] : head[2];
    u32 stride = (columns * depth / 8 + 3) & ~3u;
    if (columns > 8192 || rows > 8192) {
        SetLastError(87);
        return 0;
    }
    head[5] = stride * rows;
    if (!bits) return rows;
    u32 done = 0, kept = wxe_has_alpha(bitmap) ? UINT32_MAX : 0xffffff;
    for (; done < lines && start + done < rows && start + done < (u32)h; ++done) {
        // Scan zero is the bottom row unless the target is top-down.
        u32 y = down ? start + done : (u32)h - 1 - start - done;
        u8 *out = bits + stride * done;
        for (u32 x = 0; x < columns; ++x) {
            u32 value = x < (u32)w ? pixels[y * w + x] & kept : 0;
            if (depth == 32) {
                ((u32 *)out)[x] = value;
            } else {
                out[x * 3] = (u8)value;
                out[x * 3 + 1] = (u8)(value >> 8);
                out[x * 3 + 2] = (u8)(value >> 16);
            }
        }
    }
    return done;
}

// No printer is installed.
int WIN(StartDocA, 8) StartDocA(u32 dc, const void *info) { return (void)dc, (void)info, SetLastError(1801), -1; }
int WIN(StartPage, 4) StartPage(u32 dc) { return (void)dc, SetLastError(6), -1; }
int WIN(EndPage, 4) EndPage(u32 dc) { return (void)dc, SetLastError(6), -1; }
int WIN(EndDoc, 4) EndDoc(u32 dc) { return (void)dc, SetLastError(6), -1; }
