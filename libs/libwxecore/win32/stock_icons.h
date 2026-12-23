// SPDX-License-Identifier: MIT
// The icons LoadIcon offers without a module, drawn for the requested size.
// Shapes use a grid of 1024 units per side. Included by icons.c.
enum { STOCK_FIRST = 32512, STOCK_LAST = 32518, STOCK_GRID = 1024, STOCK_SAMPLES = 4 };
#define STOCK_WHITE 0xffffffu
#define STOCK_BLUE 0x0f6cbdu
#define STOCK_AMBER 0xfdb913u
#define STOCK_NONE 0xffffffffu

static int in_disc(int x, int y, int cx, int cy, int r) {
    x -= cx;
    y -= cy;
    return x * x + y * y <= r * r;
}
static int in_box(int x, int y, int left, int top, int right, int bottom) {
    return x >= left && x < right && y >= top && y < bottom;
}

// The color at one point, or STOCK_NONE outside of the shape.
static u32 stock_color(u32 id, int x, int y) {
    int dx = x - 512, dy = y - 512;
    switch (id) {
    case 32513: { // IDI_ERROR
        if (!in_disc(x, y, 512, 512, 470)) return STOCK_NONE;
        int a = dx - dy, b = dx + dy;
        if (a < 0) a = -a;
        if (b < 0) b = -b;
        return (a <= 70 && b <= 400) || (b <= 70 && a <= 400) ? STOCK_WHITE : 0xc42b1cu;
    }
    case 32514: // IDI_QUESTION
        if (!in_disc(x, y, 512, 512, 470)) return STOCK_NONE;
        if (in_disc(x, y, 512, 390, 185) && !in_disc(x, y, 512, 390, 95) && (dx > 0 || y < 390)) return STOCK_WHITE;
        return in_box(x, y, 467, 485, 557, 640) || in_disc(x, y, 512, 750, 58) ? STOCK_WHITE : STOCK_BLUE;
    case 32515: { // IDI_WARNING, a triangle with round corners
        static const short corner[3][2] = {{512, 130}, {110, 850}, {914, 850}};
        int inside = y >= 130 && y <= 850 && (dx < 0 ? -dx : dx) * 720 <= (y - 130) * 402;
        for (int i = 0; i < 3 && !inside; ++i) {
            // Distance to each edge of at most 60
            long long ax = corner[i][0], ay = corner[i][1], ex = corner[(i + 1) % 3][0] - ax, ey = corner[(i + 1) % 3][1] - ay;
            long long along = (x - ax) * ex + (y - ay) * ey, square = ex * ex + ey * ey, across = (x - ax) * ey - (y - ay) * ex;
            inside = in_disc(x, y, corner[i][0], corner[i][1], 60) ||
                     (along >= 0 && along <= square && across * across <= 3600 * square);
        }
        if (!inside) return STOCK_NONE;
        return in_box(x, y, 467, 330, 557, 620) || in_disc(x, y, 512, 740, 56) ? 0x3b3a39u : STOCK_AMBER;
    }
    case 32516: // IDI_INFORMATION
        if (!in_disc(x, y, 512, 512, 470)) return STOCK_NONE;
        return in_disc(x, y, 512, 285, 60) || in_box(x, y, 467, 420, 557, 770) ? STOCK_WHITE : STOCK_BLUE;
    case 32518: { // IDI_SHIELD
        int half = 380;
        if (y < 90 || y > 960) return STOCK_NONE;
        if (y > 480) half = 380 * (230400 - (y - 480) * (y - 480)) / 230400;
        if (dx < -half || dx >= half) return STOCK_NONE;
        return (dx < 0) == (y < 480) ? STOCK_BLUE : STOCK_AMBER;
    }
    default: // IDI_APPLICATION and IDI_WINLOGO, a window
        if (!in_box(x, y, 70, 140, 954, 884)) return STOCK_NONE;
        if (y < 310) return STOCK_BLUE;
        return in_box(x, y, 120, 310, 904, 834) ? 0xf3f3f3u : 0x8a8886u;
    }
}

static Icon *stock_icon(u32 id, u32 w, u32 h) {
    Icon *icon = malloc(sizeof *icon + 4 * w * h);
    if (!icon) {
        SetLastError(8);
        return NULL;
    }
    *icon = (Icon){.width = w, .height = h, .refs = 1};
    for (u32 i = 0; i < w * h; ++i) {
        u32 sum[3] = {0}, hits = 0;
        for (u32 k = 0; k < STOCK_SAMPLES * STOCK_SAMPLES; ++k) {
            u32 sx = 2 * (i % w * STOCK_SAMPLES + k % STOCK_SAMPLES) + 1, sy = 2 * (i / w * STOCK_SAMPLES + k / STOCK_SAMPLES) + 1;
            u32 c = stock_color(id, (int)(sx * STOCK_GRID / (2 * STOCK_SAMPLES * w)), (int)(sy * STOCK_GRID / (2 * STOCK_SAMPLES * h)));
            if (c == STOCK_NONE) continue;
            ++hits;
            for (int n = 0; n < 3; ++n) sum[n] += c >> 8 * n & 255;
        }
        icon->pixels[i] = hits ? (hits * 255 / (STOCK_SAMPLES * STOCK_SAMPLES)) << 24 | (sum[2] / hits) << 16 |
                                     (sum[1] / hits) << 8 | sum[0] / hits : 0;
    }
    return icon;
}
