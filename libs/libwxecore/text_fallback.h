// SPDX-License-Identifier: MIT
// Text while the thread has no window, and so no font host yet: every
// character is as wide as the average one of the font, and drawn from the
// built-in 8x16 table. Shared by gdi.c of both widths, which have Rect,
// uint16_t, max_i, min_i and the table `glyphs`.
enum {
    PLAIN_CENTER = 1, PLAIN_RIGHT = 2, PLAIN_MIDDLE = 4, PLAIN_BOTTOM = 8, PLAIN_WRAP = 0x10, PLAIN_SINGLE = 0x20,
    PLAIN_NOCLIP = 0x100, PLAIN_NOPREFIX = 0x800, PLAIN_EDIT = 0x2000, PLAIN_MOST = 65535
};
static int plain_length(const uint16_t *s, int n) {
    if (n != -1) return n;
    for (n = 0; n < PLAIN_MOST && s[n]; ++n) {}
    return n;
}
// Reads the line that starts at AT. Returns where the next one starts, and
// at N the text is over. ROOM is 0 without a limit. OUT gets the characters
// if given, up to MOST. *UNITS counts them without spaces at a break.
static int plain_line(const uint16_t *s, int n, int at, int room, unsigned flags, uint16_t *out, int most, int *units) {
    const int single = (flags & PLAIN_SINGLE) != 0;
    int count = 0, space = -1, after = 0; // units before the last space, and where the text goes on
    for (int i = at; i < n; ++i) {
        uint16_t c = s[i];
        if (c == '\n' && !single) return *units = count, i + 1;
        if (c == '\r') continue;
        if (c == '&' && !(flags & PLAIN_NOPREFIX) && (++i >= n)) break;
        c = s[i];
        if (room > 0 && count >= room && c != ' ') {
            if (space >= 0) return *units = space, after;
            if (flags & PLAIN_EDIT) return *units = count, i; // splits a long word
        }
        if (c == ' ') {
            if (space < 0 || after != i) space = count;
            after = i + 1;
        }
        if (out && count < most) out[count] = c;
        ++count;
    }
    return *units = count, n;
}
static int plain_room(const Rect *r, unsigned flags, int average) {
    return flags & PLAIN_WRAP && !(flags & PLAIN_SINGLE) ? max_i(1, (r->right - r->left) / average) : 0;
}
static int estimate_text(const uint16_t *s, int n, Rect *r, unsigned flags, int average, int height) {
    if (!s || !r || n < -1 || n > PLAIN_MOST || average < 1) return 0;
    n = plain_length(s, n);
    const int room = plain_room(r, flags, average);
    int lines = 0, widest = 0, at = 0, units;
    do {
        at = plain_line(s, n, at, room, flags, 0, 0, &units);
        widest = max_i(widest, units), ++lines;
    } while (at < n);
    r->right = r->left + widest * average;
    r->bottom = r->top + lines * height;
    return lines * height;
}
// PIXELS are WIDTH x HEIGHT with PITCH of them per row. CLIP is inside them.
static int draw_plain(const uint16_t *s, int n, const Rect *r, unsigned flags, int average, int height,
                      unsigned *pixels, int pitch, unsigned fg, unsigned bg, int opaque, Rect clip) {
    enum { MOST = 512 };
    uint16_t line[MOST];
    Rect all = *r;
    if (!pixels || average < 1 || height < 1) return 0;
    const int tall = estimate_text(s, n, &all, flags, average, height);
    if (!tall) return 0;
    n = plain_length(s, n);
    if (!(flags & PLAIN_NOCLIP)) {
        clip.left = max_i(clip.left, r->left), clip.right = min_i(clip.right, r->right);
        clip.top = max_i(clip.top, r->top), clip.bottom = min_i(clip.bottom, r->bottom);
    }
    int y = r->top, at = 0, units;
    if (flags & PLAIN_SINGLE && flags & PLAIN_MIDDLE) y += (r->bottom - y - height) / 2;
    if (flags & PLAIN_SINGLE && flags & PLAIN_BOTTOM) y = r->bottom - height;
    do {
        at = plain_line(s, n, at, plain_room(r, flags, average), flags, line, MOST, &units);
        units = min_i(units, MOST);
        int x = r->left;
        if (flags & PLAIN_CENTER) x += (r->right - x - units * average) / 2;
        else if (flags & PLAIN_RIGHT) x = r->right - units * average;
        for (int py = max_i(y, clip.top); py < min_i(y + height, clip.bottom); ++py)
            for (int px = max_i(x, clip.left); px < min_i(x + units * average, clip.right); ++px) {
                unsigned c = line[(px - x) / average];
                if (c < 32 || c > 126) c = '?';
                const unsigned bits = glyphs[(c - 32) * 16 + (unsigned)((py - y) * 16 / height)];
                if (bits & (128u >> ((px - x) % average * 8 / average))) pixels[py * pitch + px] = fg;
                else if (opaque) pixels[py * pitch + px] = bg;
            }
        y += height;
    } while (at < n);
    return tall;
}
