// SPDX-License-Identifier: MIT
// CLSID_D2D1GaussianBlur and CLSID_D2D1Shadow. Both rasterize their input at
// the resolution of the target and keep the blurred pixels until the image
// that uses them has been drawn.
#pragma once
double exp(double);
enum { MAX_DEVIATION = 250 };

// One pass over n pixels with the given distance. Pixels beyond the ends
// are transparent, or repeat the last pixel for a hard border.
static void blur_line(const Pixel *in, Pixel *out, unsigned n, unsigned step, const float *kernel, int radius, int hard) {
    for (int i = 0; i < (int)n; ++i) {
        float sum[4] = {.5f, .5f, .5f, .5f};
        for (int k = -radius; k <= radius; ++k) {
            int at = i + k;
            if (at < 0 || at >= (int)n) {
                if (!hard) continue;
                at = at < 0 ? 0 : (int)n - 1;
            }
            Pixel p = in[(size_t)at];
            float w = kernel[k < 0 ? -k : k];
            if (!p) continue;
            for (unsigned c = 0; c < 4; ++c) sum[c] += w * (p >> 8*c & 255);
        }
        Pixel p = 0;
        for (unsigned c = 0; c < 4; ++c) p |= (sum[c] < 255 ? (unsigned)sum[c] : 255) << 8*c;
        out[(size_t)i * step] = p;
    }
}
static Hr blur_pixels(Pixel *pixels, unsigned w, unsigned h, float sx, float sy, int hard) {
    unsigned longest = w > h ? w : h;
    Pixel *line = HeapAlloc(GetProcessHeap(), 0, longest * sizeof *line);
    float *kernel = HeapAlloc(GetProcessHeap(), 0, (3*(MAX_DEVIATION*8) + 2) * sizeof *kernel);
    if (line && kernel)
        for (unsigned pass = 0; pass < 2; ++pass) {
            float sigma = lower(pass ? sy : sx, MAX_DEVIATION*8), sum = 0;
            int radius = (int)(3*sigma) + (3*sigma > (int)(3*sigma));
            if (radius < 1) continue;
            for (int i = 0; i <= radius; ++i) {
                kernel[i] = (float)exp(-.5*i*i/((double)sigma*sigma));
                sum += i ? 2*kernel[i] : kernel[i];
            }
            for (int i = 0; i <= radius; ++i) kernel[i] /= sum;
            unsigned lines = pass ? w : h, n = pass ? h : w, step = pass ? w : 1;
            for (unsigned y = 0; y < lines; ++y) {
                Pixel *row = pixels + (pass ? y : (size_t)y * w);
                for (unsigned i = 0; i < n; ++i) line[i] = row[(size_t)i * step];
                blur_line(line, row, n, step, kernel, radius, hard);
            }
        }
    Hr hr = line && kernel ? 0 : NO_MEMORY;
    if (line) HeapFree(GetProcessHeap(), 0, line);
    if (kernel) HeapFree(GetProcessHeap(), 0, kernel);
    return hr;
}

// Describe the output of the effect, and also paint it for drawing. The
// clip and transform of the target do not affect the pixels.
static Hr resolve_blur(Target *t, Effect *fx, int draw, unsigned depth, ResolvedImage *result) {
    ResolvedImage in;
    Hr hr = resolve_image(t, (Target *)fx->inputs[0], NULL, 1, draw, depth + 1, &in);
    if (hr) return hr;
    int shadow = fx->type == &builtin[FX_SHADOW];
    int hard = !shadow && fx->values[2].integer == 1;
    float sigma = lower(upper(0, fx->values[0].v[0]), MAX_DEVIATION);
    Box box = in.output;
    if (!hard) box = (Box){box.l - 3*sigma, box.t - 3*sigma, box.r + 3*sigma, box.b + 3*sigma};
    Point dpi = drawing_dpi(t);
    float sx = dpi.x/96, sy = dpi.y/96;
    float w = (box.r - box.l)*sx, h = (box.b - box.t)*sy;
    *result = (ResolvedImage){.dpi = dpi, .base = box, .linear = 1};
    if (!(w >= 0 && h >= 0 && w <= MAX_EDGE && h <= MAX_EDGE)) { image_free(&in); return UNSUPPORTED; }
    result->size = (Size){(unsigned)w + (w > (unsigned)w), (unsigned)h + (h > (unsigned)h)};
    if (!draw || !result->size.w || !result->size.h) { image_free(&in); return 0; }
    result->memory = HeapAlloc(GetProcessHeap(), 8, (size_t)result->size.w * result->size.h * sizeof(Pixel));
    hr = result->memory ? image_map(&in) : NO_MEMORY;
    if (!hr) {
        const float *c = fx->values[1].v;
        Pixel color = shadow ? pack((Color){c[0], c[1], c[2], c[3]}, 1, 0) : 0;
        for (unsigned y = 0; y < result->size.h; ++y)
            for (unsigned x = 0; x < result->size.w; ++x) {
                Pixel p;
                if (!image_at(&in, box.l + (x + .5f)/sx, box.t + (y + .5f)/sy, &p)) continue;
                unsigned a = p >> 24;
                result->memory[(size_t)y * result->size.w + x] = shadow ? bitmap_lerp(0, color, a + (a > 127)) : p;
            }
        hr = image_unmap(&in);
        if (!hr) hr = blur_pixels(result->memory, result->size.w, result->size.h, sigma*sx, sigma*sy, hard);
    }
    image_free(&in);
    if (hr) image_free(result);
    return hr;
}
